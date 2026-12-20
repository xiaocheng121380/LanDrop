# Embedded font

`NotoSansSC-subset.ttf` is a lightweight subset of
[Noto Sans SC](https://github.com/google/fonts/tree/main/ofl/notosanssc)
from Google Fonts, used only by the native desktop window.

- Source: `NotoSansSC[wght].ttf` (variable font, SIL Open Font License 1.1).
- The subset covers ASCII, GB2312 Chinese characters and the extra symbols used
  by the desktop UI, so user-chosen Chinese folder names also render offline.
- The variable font was reduced with `fontTools.subset`, then pinned to the
  Medium weight (`wght=500`) with `fontTools.varLib.instancer`.
- License and copyright: see [OFL.txt](OFL.txt).

The browser UI does not use this file; it uses the fonts already installed on
the visitor's device.
