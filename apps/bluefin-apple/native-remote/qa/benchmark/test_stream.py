import unittest

import stream


PRODUCER = """strict=true missed_deadlines=10 planned=720
width=1920 height=1080 target_hz=60 duration_s=10.0 warmup_s=2 submitted=650 backpressure=60
drain_us=350000 expected=649 finished=649
metal_frames=649 invalid=0 fps=54.5 p50_us=7200 p95_us=13500 max_us=18000
discarded_reference_frames=1
"""
RECEIVER = """return_receipts=649
direct=644 relayed=2 unknown=3
received=649 elapsed_until_close_ms=12295.49
"""


class GeneratedTrial(unittest.TestCase):
    def test_recovery_is_visible(self):
        result = stream.inspect(PRODUCER, 0, RECEIVER)
        self.assertFalse(result['physical_qualification'])
        self.assertEqual(result['including_warmup']['discarded'], 1)
        self.assertEqual(result['fps'], 54.5)
        self.assertTrue(result['includes_receiver'])
        self.assertFalse(stream.inspect(PRODUCER, 0)['includes_receiver'])

    def test_a_successful_exit_is_insufficient(self):
        for before, after in [('missed_deadlines=10', 'missed_deadlines=0'),
                              ('invalid=0', 'invalid=1'), ('finished=649', 'finished=648'),
                              ('discarded_reference_frames=1', 'discarded_reference_frames=0'),
                              ('fps=54.5', 'fps=nan'), ('fps=54.5', 'fps=64'),
                              ('p50_us=7200', 'p50_us=17000'), ('warmup_s=2', 'warmup_s=0'),
                              ('duration_s=10.0', 'duration_s=9.5'), ('strict=true', 'strict=false'),
                              ('expected=649', 'expected=649 expected=649')]:
            with self.subTest(field=before), self.assertRaises(ValueError):
                stream.inspect(PRODUCER.replace(before, after), 0)
        for suffix in (PRODUCER, 'qa_failed=encoder', 'incomplete=viewer'):
            with self.assertRaises(ValueError):
                stream.inspect(PRODUCER + suffix, 0)
        with self.assertRaises(ValueError):
            stream.inspect(PRODUCER, 8)

    def test_incomplete_return(self):
        for wrong in ('', RECEIVER * 2, RECEIVER.replace('relayed=2', 'relayed=0'),
                      RECEIVER.replace('receipts=649', 'receipts=648')):
            with self.assertRaises(ValueError):
                stream.inspect(PRODUCER, 0, wrong)
