"""Reconcile a generated NativeLoop test, optionally with its Linux return leg.

Use a single producer invocation and its documented exit status. The optional
receiver log must contain exactly one completed lan_fixture reflect run. These
records are operator-provided diagnostics, never proof of physical delivery.
"""
import argparse
import json
from pathlib import Path
import re


def require(condition, reason):
    if not condition:
        raise ValueError(reason)


def fields(text, name):
    require(0 < len(text) <= 65_536, "Invalid log size")
    data = {}
    for line in text.splitlines():
        if re.match(r'^' + re.escape(name) + r'=', line):
            require(not data, "Duplicate " + name)
            for pair in line.split():
                key, sep, value = pair.partition('=')
                require(key and sep and value and key not in data, "Invalid " + name)
                data[key] = value
    require(data, "Missing " + name)
    return data


def number(record, field):
    text = record.get(field, '')
    require(re.fullmatch('[0-9]{1,15}', text), "Invalid " + field)
    return int(text)


def decimal(record, field):
    text = record.get(field, '')
    require(re.fullmatch(r'[0-9]{1,8}(?:\.[0-9]{1,24})?', text), "Invalid " + field)
    return float(text)


def inspect(producer, status, receiver=None):
    require(status == 0 and not any(s in producer for s in ('incomplete=', 'qa_failed=')),
            'Producer failed')
    schedule = fields(producer, 'strict')
    mode = fields(producer, 'width')
    output = fields(producer, 'metal_frames')
    drain = fields(producer, 'drain_us')
    lost = number(fields(producer, 'discarded_reference_frames'), 'discarded_reference_frames')
    hz = number(mode, 'target_hz')
    warm = number(mode, 'warmup_s')
    secs = decimal(mode, 'duration_s')
    sent = number(mode, 'submitted')
    planned = number(schedule, 'planned')
    missed = number(schedule, 'missed_deadlines')
    skipped = number(mode, 'backpressure')
    rendered = number(output, 'metal_frames')
    require(schedule.get('strict') == 'true' and warm == 2 and 1 <= hz <= 240 and secs > 0,
            'Unexpected scheduling mode')
    require(planned % hz == 0 and 1 <= planned // hz - warm <= 3600 and
            abs(planned / hz - warm - secs) < 0.15, 'Measurement duration mismatch')
    require(planned == missed + skipped + sent and sent > hz, 'Source imbalance')
    require(number(output, 'invalid') == 0 and rendered > 0 and
            rendered == sent - lost == number(drain, 'expected') == number(drain, 'finished'),
            'Output imbalance')
    fps = decimal(output, 'fps')
    samples = round(fps * secs)
    require(0 < samples <= rendered and abs(samples - fps * secs) < 0.01 and
            samples <= planned - warm * hz + 4, 'Invalid measured frame count')
    p50, p95, worst = (number(output, k) for k in ('p50_us', 'p95_us', 'max_us'))
    require(p50 <= p95 <= worst, 'Frame ages out of order')
    if receiver is not None:
        counts = fields(receiver, 'direct')
        arrivals = number(fields(receiver, 'received'), 'received')
        returned = number(fields(receiver, 'return_receipts'), 'return_receipts')
        require(sum(number(counts, k) for k in ('direct', 'relayed', 'unknown')) ==
                arrivals == returned == rendered, 'Return path imbalance')
    return dict(source='generated', sink='offscreen_metal', target_hz=hz,
                width=number(mode, 'width'), height=number(mode, 'height'), measured_seconds=secs,
                fps=fps, median_age_us=p50, p95_age_us=p95, maximum_age_us=worst,
                drain_us=number(drain, 'drain_us'), includes_receiver=receiver is not None,
                including_warmup=dict(planned=planned, missed_deadlines=missed, backpressure=skipped,
                                      submitted=sent, discarded=lost, rendered=rendered),
                physical_qualification=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('producer', type=Path)
    parser.add_argument('--exit-code', type=int, required=True)
    parser.add_argument('--receiver', type=Path)
    args = parser.parse_args()
    try:
        result = inspect(args.producer.read_text(), args.exit_code,
                         args.receiver.read_text() if args.receiver else None)
    except (OSError, ValueError) as exc:
        parser.exit(2, str(exc) + '\n')
    print(json.dumps(result, indent=2, allow_nan=False))


if __name__ == '__main__':
    main()
