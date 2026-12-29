import unittest
from capture import inspect

LOG = '''source_mode_hz=60 screen_max_hz=60 panel_visible=false high_refresh_eligible=false
source=owned_panel capture_hz=30 redraw_hz=120 invalid=0 callbacks=360 source_gap=360
callback_gap=360 measured_skip=0 encode_submit_mean_us=500'''


class CaptureTests(unittest.TestCase):
    def test_occluded_source_cannot_establish_hardware_limit(self):
        result = inspect(LOG)
        self.assertFalse(result['high_refresh_eligible'])
        self.assertFalse(result['hardware_encoder_limit_established'])
        self.assertEqual(result['encoder_backpressure_frames'], 0)

    def test_reported_eligibility_still_needs_visible_high_refresh_display(self):
        self.assertFalse(inspect(LOG.replace('high_refresh_eligible=false', 'high_refresh_eligible=true'))['high_refresh_eligible'])
        complete = LOG.replace('panel_visible=false', 'panel_visible=true').replace('screen_max_hz=60', 'screen_max_hz=120').replace('source_mode_hz=60', 'source_mode_hz=120').replace('high_refresh_eligible=false', 'high_refresh_eligible=true')
        self.assertTrue(inspect(complete)['high_refresh_eligible'])
        self.assertFalse(inspect(complete)['physical_input_to_photon_verified'])

    def test_incomplete_nonfinite_and_failed_capture_rejected(self):
        for broken in [LOG.replace('capture_hz=30', ''), LOG.replace('invalid=0', 'invalid=1'), LOG.replace('capture_hz=30', 'capture_hz=nan'), LOG + '\nwindow_test_failed domain=example code=1']:
            with self.subTest(broken=broken):
                with self.assertRaises(ValueError):
                    inspect(broken)


if __name__ == '__main__':
    unittest.main()
