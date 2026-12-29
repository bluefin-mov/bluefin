#!/usr/bin/env python3
"""Admit one foreground Bluefin build on explicitly provisioned storage."""
import argparse
from contextlib import contextmanager
import fcntl
import math
import os
from pathlib import Path
import re
import signal
import stat
import subprocess
import sys
import time

GIB = 1024 ** 3
REPO = Path(__file__).resolve().parents[1]
DIRECTORY = os.O_DIRECTORY | os.O_RDONLY | os.O_NOFOLLOW
POLL_SECONDS = 2


class Refused(Exception):
    """A safe diagnostic that never includes private paths or build arguments."""


def require(condition, message):
    if not condition:
        raise Refused(message)


@contextmanager
def storage(raw):
    path = Path(raw)
    require(path.is_absolute() and str(path) == raw and not raw.startswith('//')
            and '..' not in path.parts and raw.isprintable() and '=' not in raw,
            'Use a canonical absolute build root.')
    require(path != REPO and REPO not in path.parents and path not in REPO.parents
            and path != Path.home().resolve() and path != Path.cwd() and path not in Path.cwd().parents,
            'Use a dedicated directory outside source that does not contain the working directory.')
    # Walk from a trusted descriptor. Never follow a redirect at any component.
    fd = os.open('/', DIRECTORY)
    try:
        for part in path.parts[1:]:
            child = os.open(part, DIRECTORY, dir_fd=fd)
            os.close(fd)
            fd = child
            info = os.fstat(fd)
            require(info.st_uid in (0, os.geteuid())
                    and (not info.st_mode & 0o022 or info.st_mode & stat.S_ISVTX),
                    'Untrusted build root ancestor.')
            require(part != '.git', 'Keep storage outside source.')
            try:
                os.stat('.git', dir_fd=fd, follow_symlinks=False)
            except FileNotFoundError:
                pass
            else:
                raise Refused('Keep storage outside source.')
        require(info.st_uid == os.geteuid() and stat.S_IMODE(info.st_mode) == 0o700,
                'Provide an existing private build root owned by this user with mode 0700.')
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise Refused('Another build holds this storage. Retry later.') from None
        yield fd
    finally:
        os.close(fd)


def space(fd):
    fs = os.fstatvfs(fd)
    require(fs.f_frsize > 0 and 0 < fs.f_bavail <= fs.f_blocks and 100000 <= fs.f_favail <= fs.f_files,
            'Insufficient or unknown free space or inodes.')
    return fs.f_frsize * fs.f_bavail


def pressure():
    cpus = os.cpu_count()
    load = os.getloadavg()[0]
    require(cpus and math.isfinite(load) and load >= 0, 'CPU load unavailable.')
    busy = load >= cpus
    metrics = [f'load1={load:.2f}', f'cpus={cpus}']
    if sys.platform == 'linux':
        for resource, limit in [('cpu', 50), ('io', 15), ('memory', 5)]:
            sample = Path('/proc/pressure', resource).read_text()
            match = re.search(r'^some avg10=(\d+(?:\.\d+)?) ', sample, re.M)
            require(match and 0 <= float(match[1]) <= 100, 'Invalid Linux pressure sample.')
            value = float(match[1])
            metrics.append(f'{resource}_psi10={value:.2f}%')
            busy |= value >= limit
        available = re.search(r'^MemAvailable:\s+(\d+) kB$', Path('/proc/meminfo').read_text(), re.M)
        require(available, 'Memory availability unknown.')
        memory = int(available[1]) * 1024
        metrics.append(f'available_memory={memory/GIB:.1f}GiB')
        busy |= memory < 4 * GIB
    else:
        require(sys.platform == 'darwin', 'Requires Linux or macOS.')
    print(' '.join(metrics), file=sys.stderr, flush=True)
    require(not busy, 'Host under pressure. Retry later.')


def admit(fd, budget, reserve):
    free = space(fd)
    print(f'available={free/GIB:.1f}GiB budget={budget//GIB}GiB reserve={reserve//GIB}GiB',
          file=sys.stderr, flush=True)
    require(free >= budget + reserve, 'Insufficient build space. No cleanup attempted.')
    pressure()
    # Other writers count against this allowance. Avoid rewalking a live Cargo tree.
    return free - budget


def mount(fd):
    if sys.platform == 'linux':
        # st_dev alone cannot distinguish bind mounts.
        fields = Path(f'/proc/self/fdinfo/{fd}').read_text()
        value = re.search(r'^mnt_id:\s+(\d+)$', fields, re.M)
        require(value, 'Cannot verify scratch mount.')
        return int(value[1])
    return os.fstat(fd).st_dev


def remove_contents(fd, volume):
    with os.scandir(fd) as entries:
        for entry in entries:
            if entry.is_dir(follow_symlinks=False):
                child = os.open(entry.name, DIRECTORY, dir_fd=fd)
                try:
                    require(mount(child) == volume, 'Refusing to cross a mounted directory.')
                    remove_contents(child, volume)
                finally:
                    os.close(child)
                os.rmdir(entry.name, dir_fd=fd)
            else:
                os.unlink(entry.name, dir_fd=fd)


@contextmanager
def workspace(root, base, name):
    require(re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9_-]{0,63}', name),
            'Use a short, fresh alphanumeric run name with optional hyphens or underscores.')
    try:
        os.mkdir(name, 0o700, dir_fd=root)
    except FileExistsError:
        raise Refused('Run already exists. Choose a fresh name.') from None
    run = os.open(name, DIRECTORY, dir_fd=root)
    try:
        for directory in ('core', 'apps', 'scratch'):
            os.mkdir(directory, 0o700, dir_fd=run)
        scratch = os.open('scratch', DIRECTORY, dir_fd=run)
        try:
            volume = mount(root)
            require(mount(scratch) == volume, 'Unexpected scratch mount.')
            for directory in ('tmp', 'target', 'derived', 'tests', 'modules'):
                os.mkdir(directory, 0o700, dir_fd=scratch)
            dest = base / name
            work = dest / 'scratch'
            env = os.environ.copy()
            for key in ('CARGO_BUILD_BUILD_DIR', 'CARGO_BUILD_TARGET_DIR', 'CARGO_MAKEFLAGS',
                        'MAKEFLAGS', 'MFLAGS'):
                env.pop(key, None)
            env.update(CARGO_TARGET_DIR=str(work / 'target'), BLUEFIN_CORE_OUT=str(dest / 'core'),
                       BLUEFIN_APP_OUT=str(dest / 'apps'), BLUEFIN_XCODE_DERIVED=str(work / 'derived'),
                       BLUEFIN_TEST_CACHE=str(work / 'tests'), CLANG_MODULE_CACHE_PATH=str(work / 'modules'),
                       TMPDIR=str(work / 'tmp'), TMP=str(work / 'tmp'), TEMP=str(work / 'tmp'),
                       CARGO_INCREMENTAL='0', CARGO_BUILD_JOBS='1', BLUEFIN_XCODE_JOBS='1',
                       RAYON_NUM_THREADS='1', RUST_TEST_THREADS='1', CMAKE_BUILD_PARALLEL_LEVEL='1',
                       MAKEFLAGS='-j1')
            try:
                yield env
            finally:
                # Never reopen a run by name to clean it, even after a failed build.
                require(os.path.samestat(os.fstat(scratch),
                                         os.stat('scratch', dir_fd=run, follow_symlinks=False)),
                        'Scratch changed. Leaving it untouched.')
                remove_contents(scratch, volume)
                os.rmdir('scratch', dir_fd=run)
        finally:
            os.close(scratch)
    finally:
        os.close(run)


def execute(command, env, fd, floor):
    cancelled = None

    def cancel(signum, frame):
        nonlocal cancelled
        cancelled = signum

    previous = {sig: signal.signal(sig, cancel) for sig in (signal.SIGINT, signal.SIGTERM, signal.SIGHUP)}
    try:
        require(space(fd) >= floor, 'Build allowance exhausted before launch.')
        if cancelled:
            return 128 + cancelled
        child = subprocess.Popen(command, env=env, start_new_session=True)
        try:
            while True:
                if cancelled:
                    return 128 + cancelled
                try:
                    status = child.wait(timeout=POLL_SECONDS)
                except subprocess.TimeoutExpired:
                    status = None
                require(space(fd) >= floor, 'Build allowance exhausted. Stopping this build.')
                if status is not None and not cancelled:
                    return status if status >= 0 else 128 - status
        finally:
            if child.returncode is None:
                # Keep the group leader unreaped through escalation. Even if it
                # exits on TERM, a compiler grandchild may still be writing.
                try:
                    os.killpg(child.pid, signal.SIGTERM)
                    time.sleep(1)
                    os.killpg(child.pid, signal.SIGKILL)
                except ProcessLookupError:
                    pass
                finally:
                    child.wait()
    finally:
        for sig, handler in previous.items():
            signal.signal(sig, handler)


def main():
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument('--root', required=True, help='existing private directory on build storage')
    parser.add_argument('--budget-gib', type=int, default=32, help='build allowance (default 32)')
    parser.add_argument('--reserve-gib', type=int, default=16, help='free space to preserve (minimum 16)')
    actions = parser.add_subparsers(dest='action', required=True)
    actions.add_parser('check', help='check admission without writing')
    run = actions.add_parser('run', help='create a fresh run and execute one foreground command')
    run.add_argument('name')
    run.add_argument('command', nargs=argparse.REMAINDER)
    args = parser.parse_args()
    if args.budget_gib < 1 or args.reserve_gib < 16:
        parser.error('Use a positive allowance and reserve at least 16 GiB.')
    if args.action == 'run' and not args.command:
        parser.error('Specify a foreground build command.')
    with storage(args.root) as fd:
        floor = admit(fd, args.budget_gib * GIB, args.reserve_gib * GIB)
        if sys.platform == 'linux':
            allowed = sorted(os.sched_getaffinity(0))
            require(allowed and os.access('/usr/bin/ionice', os.X_OK),
                    'Cannot apply Linux CPU and I/O controls.')
        if args.action == 'check':
            return 0
        os.umask(0o077)
        os.nice(10)
        command = args.command
        if sys.platform == 'linux':
            os.sched_setaffinity(0, {allowed[os.getpid() % len(allowed)]})
            command = ['/usr/bin/ionice', '-c', '3', '--', *command]
        with workspace(fd, Path(args.root), args.name) as env:
            return execute(command, env, fd, floor)


if __name__ == '__main__':
    try:
        sys.exit(main())
    except Refused as error:
        sys.exit(f'Build guard: {error}')
    except (OSError, ValueError, subprocess.SubprocessError):
        sys.exit('Build guard: cannot verify storage, measure resources, run command or finish cleanup.')
