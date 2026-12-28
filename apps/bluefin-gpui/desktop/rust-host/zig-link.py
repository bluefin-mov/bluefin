#!/usr/bin/env python3
"""Optional Linux build machine linker for the GNU desktop targets."""
import os
from pathlib import Path
import shlex
import subprocess
import sys

# Zig provides the C runtime and libunwind in place of GCC's archive group.
target = os.environ['BLUEFIN_ZIG_TARGET']
skip = {'-lgcc_s', '-lgcc', '-nodefaultlibs', '-Wl,-O1', '-fuse-ld=lld'}
if 'windows' in target:
    skip.update({'-lmsvcrt', '-lgcc_eh', '-lmingw32', '-lmingwex', '-l:libpthread.a'})
replace = {
    '-lsynchronization': '-lapi-ms-win-core-synch-l1-2-0',
}
# Zig 0.14 does not forward the Cortex-A53 workaround. Keep rustc's
# requested fix by replaying the final link with the system's LLVM linker.
fix_a53 = '-mfix-cortex-a53-843419' in sys.argv
skip.add('-mfix-cortex-a53-843419')
args = [replace.get(arg, arg) for arg in sys.argv[1:] if arg not in skip]
zig = str(Path(os.environ['BLUEFIN_ZIG_ROOT']) / 'zig')
cmd = [zig, 'cc', '-target', target, '-funwind-tables', '-lunwind', *args]
if not fix_a53:
    os.execv(zig, cmd)
link = subprocess.run([*cmd, '-v'], stderr=subprocess.PIPE, text=True)
if link.returncode:
    sys.exit(link.stderr)
line, = [shlex.split(line) for line in link.stderr.splitlines()
         if line.startswith('ld.lld ') and ' --entry ' in line and ' -shared ' not in line]
if 'aarch64linux' not in line or '-o' not in line:
    sys.exit('Expected a single AArch64 ELF link.')
os.execvp('ld.lld', ['ld.lld', '--fix-cortex-a53-843419', *line[1:]])
