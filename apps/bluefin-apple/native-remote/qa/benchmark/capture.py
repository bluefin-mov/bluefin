"""Classify an owned-window diagnostic without claiming physical display latency."""
import argparse
import json
import re
from pathlib import Path


def inspect(text):
    fields = {}
    for key, value in re.findall(r'\b([a-z][a-z_]+)=([^\s]+)', text):
        fields[key] = value
    required = ('source_mode_hz', 'screen_max_hz', 'panel_visible', 'high_refresh_eligible',
                'source', 'capture_hz', 'redraw_hz', 'invalid', 'callbacks', 'source_gap',
                'callback_gap', 'measured_skip', 'encode_submit_mean_us')
    if any(k not in fields for k in required) or 'window_test_failed' in text:
        raise ValueError('Incomplete capture diagnostic')
    if fields['source'] != 'owned_panel' or fields['invalid'] != '0':
        raise ValueError('Invalid source or decoded output')
    number = lambda key: float(fields[key])
    for key in ('source_mode_hz', 'screen_max_hz', 'capture_hz', 'redraw_hz',
                'encode_submit_mean_us', 'measured_skip'):
        value = number(key)
        if not 0 <= value < float('inf'):
            raise ValueError('Invalid numeric diagnostic')
    visible = fields['panel_visible'] == 'true'
    eligible = visible and fields['high_refresh_eligible'] == 'true' and number('screen_max_hz') >= 120 and number('source_mode_hz') >= 120
    if fields['high_refresh_eligible'] not in ('true', 'false') or fields['panel_visible'] not in ('true', 'false'):
        raise ValueError('Invalid visibility diagnostic')
    return dict(source='owned_panel', capture_hz=number('capture_hz'),
                redraw_hz=number('redraw_hz'), display_mode_hz=number('source_mode_hz'),
                visible=visible, high_refresh_eligible=eligible,
                encoder_backpressure_frames=int(fields['measured_skip']),
                encode_submit_mean_us=number('encode_submit_mean_us'),
                physical_input_to_photon_verified=False,
                hardware_encoder_limit_established=False)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('log', type=Path)
    args = parser.parse_args()
    try:
        result = inspect(args.log.read_text())
    except (OSError, ValueError) as error:
        parser.exit(2, str(error) + '\n')
    print(json.dumps(result, indent=2, allow_nan=False))


if __name__ == '__main__':
    main()
