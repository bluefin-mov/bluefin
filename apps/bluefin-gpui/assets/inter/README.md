# Inter for GPUI

The WebAssembly client varies weight from 100 to 900. It uses the default
optical size of 14 for all text. The included font fixes that unused axis
at its default and preserves the original character map and weight range.

The input is the Google Fonts Inter variable TTF with SHA-256
`29160a80ff49ddcab2c97711247e08b1fab27a484a329ce8b813d820dc559031`.
To reproduce the web font from that file, use fontTools 4.69.1.

```python
from fontTools.ttLib import TTFont
from fontTools.varLib.instancer import instantiateVariableFont

font = TTFont("Inter[opsz,wght].ttf", recalcTimestamp=False)
instantiateVariableFont(font, {"opsz": None}).save("Inter[wght].ttf")
```

The Inter Project Authors retain copyright. See OFL.txt for the SIL Open
Font License and Web-OFL.txt for the separate Latin entry-screen subset.
