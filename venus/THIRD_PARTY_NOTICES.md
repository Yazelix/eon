# Third-party notices

## OpenAI logomark

`assets/openai-blossom-104.alpha` is a rasterized mask of
`examples/agents_sdk/deployment_manager/frontend/src/openai-logomark.svg` from
[`openai/openai-cookbook`](https://github.com/openai/openai-cookbook) at commit
`263b2d5b7b63836c4ea30ee9709e65b7a50cbf6f`. The upstream file is
provided under the following MIT license:

> MIT License
>
> Copyright (c) 2025 OpenAI
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

OpenAI retains its marks. Eon's Apache-2.0 license does not grant
rights to the OpenAI name or Blossom as trademarks. Their use remains subject
to [OpenAI's brand guidelines](https://openai.com/brand/).

## Claude Spark

`assets/claude-spark-clay.svg` is the unaltered official `Claude Spark - Clay.svg`
(`Anthropic media resources/Anthropic logos/Claude logos/3 Claude Spark/SVG/Claude Spark - Clay.svg`,
94×94 square viewBox, `#D97757` Clay fill) from
[Anthropic's official press kit](https://www.anthropic.com/press-kit)
(redirect target
`https://assets.claude.com/ae59ca4ca194dac9c9dc3bc78c5829468cb0e8af.zip`,
retrieved `2026-12-20` UTC).

- Press-kit archive SHA-256 (`26,465,941` bytes):
  `c68ac92df86c825f95177e24016fcc9a8863a3fd4ca344fe6f0700b2c1e07151`
- Original SVG SHA-256 (`2,580` bytes):
  `6d53db4be375e899c937c26cf16684a80d6e869b1928d72b37748bef2560e219`

The complete 94×94 square SVG canvas is rasterized directly without cropping,
recolouring, proportion edits, or padding changes. The 16, 20, 24, and 32px
PNGs correspond to the default 1x, 1.25x, 1.5x, and 2x Eon Bar quota chip
sizes, and their `.rgba` files store 8-bit premultiplied RGBA pixels. The
104px premultiplied RGBA raster serves other font sizes and scales through the
shared glyph-cache sampler, and its intermediate PNG is not shipped. At draw
time, Venus renders the mark untinted in its supplied Clay colour (`#D97757`)
and transparency.

Prepared with `rsvg-convert` 2.63.4 (cairo 1.18.6) and ImageMagick 7.1.2-36
Q16 for SIDE 16, 20, 24, 32, and 104:

```sh
rsvg-convert --width=SIDE --height=SIDE --output=claude-spark-clay-SIDE.png claude-spark-clay.svg
magick claude-spark-clay-SIDE.png -channel RGB -fx 'u*u.a' +channel -depth 8 rgba:claude-spark-clay-SIDE.rgba
```

SHA-256 values (paths relative to `assets/`):

| File | SHA-256 |
| --- | --- |
| `claude-spark-clay.svg` | `6d53db4be375e899c937c26cf16684a80d6e869b1928d72b37748bef2560e219` |
| `claude-spark-clay-16.png` | `5a4e1a379a4edc62a84b436336c6df12b4f22f1f5b73d8ee9af236bb889f6ec6` |
| `claude-spark-clay-16.rgba` | `f48986606730993c98369e47ec2dccb5dbaa230516cbdaf56b607ef53483dc21` |
| `claude-spark-clay-20.png` | `cc63b1a6953fc7d0da559cab38b8181ca64cdff99d4ba7c0663178d5707c6fdf` |
| `claude-spark-clay-20.rgba` | `ba9b3ff985ccf8eaac3b49c082e00a10905ca05aa03b1d818b2190dfa324ee70` |
| `claude-spark-clay-24.png` | `b4f54945777b7163d2b7cd27c48b25e63930cdd5aaa4bf9fcfe6c84124060415` |
| `claude-spark-clay-24.rgba` | `5ca0bcc8cade71aa4a83beccb08fb8491f60e7e731d6dd9ec9bd0a15d5a7a7fc` |
| `claude-spark-clay-32.png` | `bf22d207493108f912d5f5c56d61104567a5e14f9ae33a54eec1affe0313db06` |
| `claude-spark-clay-32.rgba` | `2d40dc151030d58bea8b12104c3a40b5872a04632ee3eca5077bf410b83af2b6` |
| `claude-spark-clay-104.rgba` | `f78a976405f59e19a4a76caee3047695125c849af6dcad483bd908fd9dd0c1f2` |

Copyright Anthropic PBC. No permissive copyright licence is claimed, and Eon's
Apache-2.0 licence grants no rights to Anthropic's artwork or trademarks.
[Anthropic's Trademark Guidelines](https://www.anthropic.com/legal/trademark-guidelines)
(read 2026-12-20 UTC) require prior approval, supplied unaltered artwork,
readable placement and clear spacing, no trademark symbols, and no implied
endorsement or affiliation, and note that permission may be terminated at any
time. In Eon, the Claude Spark in Clay appears only on Eon Bar Claude quota
chips beside the quota reading, with hover and accessibility text naming
Claude and the window, and never on agent sidebar or inbox rows.

By Lucca's decision of 2026-11-13, Eon uses this mark for identification only,
with the art unaltered and no implied endorsement or affiliation:

> "this is nothing for us to worry about, in practice, they add this to protect
> from people trying to use the logo for bad practices"

## Claude Code standalone Clawd symbol

`assets/claude-code-clawd.svg` is the unaltered original
`extension/resources/clawd.svg` from Anthropic's published
[Claude Code VS Code extension](https://marketplace.visualstudio.com/items?itemName=Anthropic.claude-code),
version 2.1.323, publisher `Anthropic`.
[Original VSIX download](https://anthropic.gallery.vsassets.io/_apis/public/gallery/publisher/anthropic/extension/claude-code/2.1.323/assetbyname/Microsoft.VisualStudio.Services.VSIXPackage).
Retrieved 2026-11-13. Original SVG SHA-256:
`9ca6ebb33e268ff95ded9b927ceb53f22deecf4f1de9988f088437621c85154c`.
The containing VSIX SHA-256 is
`310d16dfb872f1f28b30189517765d790c9c077310cca55bd45b40394c1147b2`.

`assets/claude-code-clawd-256.rgba` rasterizes the complete 47×38 SVG canvas,
uniformly scales it to fit 256×256 pixels, pads transparently to square and
stores it as 8-bit premultiplied RGBA. The supplied terracotta fill `#D97757`
and transparent eyes/background are retained; no path, crop or colour edit.
RGBA SHA-256:
`8f1969bb128bbc158d2b331ac4a428c9197a4abc921253f18c2d0d4cc7d5fb6b`.

The 22px, 33px and 44px Clawd PNGs proportionally scale the unedited SVG to
whole-pixel column starts, with the sub-pixel edge trim described below.
The source's eleven column starts have a
4.1511431-unit pitch. Each pitch occupies 2, 3 or 4 pixels, respectively;
the first column starts at x=0. The original overlapping rectangles extend
past that grid: the right canvas edge trims 0.068/0.102/0.136 pixels of painted
fringe. Colours, paths and internal transparency are unchanged. Horizontal
edges retain the SVG's fractional vertical pitch; this is not a claim that
all artwork edges land on whole pixels. The art top is rounded to a whole
pixel near vertical centre. RGBA files store premultiplied alpha.

Default 1x and 1.25x use 22px, 1.5x uses 33px and 2x uses 44px. Other requested
sizes use the existing cache-time sampler from the complete 256px raster;
those sizes can be softer. No bitmap is enlarged or scaled while drawing.

Exact decimal arguments for byte-for-byte reproduction:

| SIDE | SCALE | LEFT | TOP |
| --- | --- | --- | --- |
| 22 | 0.481795002442 | -0.448439852628 | 1.547854180214 |
| 33 | 0.722692503662 | -0.672659778941 | 2.321781270320 |
| 44 | 0.963590004883 | -0.896879705255 | 4.095708360427 |

```sh
rsvg-convert --zoom=SCALE --page-width=SIDE --page-height=SIDE --left=LEFT --top=TOP --output=claude-code-clawd-SIDE.png claude-code-clawd.svg
magick claude-code-clawd-SIDE.png -channel RGB -fx 'u*u.a' +channel -depth 8 rgba:claude-code-clawd-SIDE.rgba
```

Preparation uses librsvg 2.62.3 and ImageMagick 7.1.2-34 Q16-HDRI. SHA-256:

| File | SHA-256 |
| --- | --- |
| `claude-code-clawd-22.png` | `40412285c4931e7df5193473cd301f146aa23cd373e0bbfd2ea3e26e068d35e2` |
| `claude-code-clawd-22.rgba` | `862167f874de6e3a2348dd2cea1cdb7add3afe10187816b748aa092e39972d64` |
| `claude-code-clawd-33.png` | `8ec85689732f93a5cec80fe8d637db7f697832425a0b6f9cada289e3fbcccf41` |
| `claude-code-clawd-33.rgba` | `c3d8c916c4efb305d305d2319e14c06f15e275f9f7ff1a4b47958bc72c993d51` |
| `claude-code-clawd-44.png` | `2a118cb1a7e2ec3560dd4752cd4302ad17bc17b725118bd6c99db6292d09bc7c` |
| `claude-code-clawd-44.rgba` | `0355088c462c27ec5fe81cdfa91b4771739e37cea08d9e617726fe9581e8cbf4` |

Copyright Anthropic PBC. No copyright licence; used under the vendor's brand
terms. The extension reserves Anthropic's rights and points to its
[Claude Code legal agreements](https://code.claude.com/docs/en/legal-and-compliance).
[Anthropic's Trademark Guidelines](https://www.anthropic.com/legal/trademark-guidelines)
(read 2026-11-13) require prior approval, supplied unaltered art, readable
placement and spacing, and no implied endorsement or affiliation; permission
may be terminated. These sources are not a permissive copyright licence or
an independent redistribution grant. Eon's Apache-2.0 licence grants no
rights to Anthropic's artwork or trademarks.

By Lucca's decision of 2026-11-13, Eon uses this mark for identification only,
with the art unaltered and no implied endorsement or affiliation:

> "this is nothing for us to worry about, in practice, they add this to protect
> from people trying to use the logo for bad practices"


## Codex app icon

`assets/codex-app-icon.png` is the unaltered 104×104 transparent sRGBA PNG
`extension/webview/assets/codex-app-ga-logo.dfddfb85d7.png` from OpenAI's official
Visual Studio Marketplace extension
[`openai.chatgpt`](https://marketplace.visualstudio.com/items?itemName=openai.chatgpt)
("Codex – OpenAI's coding agent"), version `26.51212.42035` (published
`2026-12-16T08:38:37.367Z`, retrieved `2026-12-16`).

- VSIX package URL:
  `https://openai.gallerycdn.vsassets.io/extensions/openai/chatgpt/26.51212.42035/1797408150331/Microsoft.VisualStudio.Services.VSIXPackage`
- VSIX SHA-256:
  `a30259269ae90e096dfb435e45aa221961549e3e68109aaf6d32df6573e97d84`
- Original PNG SHA-256 (`9,974` bytes):
  `8e82b26c98a10e45798ce48124515720657f7735fb8d0853b3f087eaa8a6b74e`

The complete 104×104 canvas stays unaltered without cropping, recolouring, or
redrawing. The 22px, 33px, and 44px PNGs are downscaled directly from
`codex-app-icon.png` at the corresponding default 1x/1.25x, 1.5x, and 2x row
sizes using ImageMagick Lanczos with PNG timestamp and metadata chunks stripped
for deterministic output. The RGBA files store those pixels with premultiplied
alpha. The 104px premultiplied RGBA raster serves other font sizes and scales
through the shared sampler.

Preparation uses ImageMagick 7.1.2-36 Q16-HDRI:

```sh
for SIDE in 22 33 44
do
  magick codex-app-icon.png -filter Lanczos -resize "${SIDE}x${SIDE}!" -strip -define png:exclude-chunk=date,time "codex-app-icon-${SIDE}.png"
  magick "codex-app-icon-${SIDE}.png" -channel RGB -fx 'u*u.a' +channel -depth 8 "rgba:codex-app-icon-${SIDE}.rgba"
done
magick codex-app-icon.png -channel RGB -fx 'u*u.a' +channel -depth 8 rgba:codex-app-icon-104.rgba
```

SHA-256 values (paths relative to `assets/`):

| File | SHA-256 |
| --- | --- |
| `codex-app-icon.png` | `8e82b26c98a10e45798ce48124515720657f7735fb8d0853b3f087eaa8a6b74e` |
| `codex-app-icon-22.png` | `b838c30949b77b22b534a5f1c04e183f6f9a7965d0cd7e87d2b19b0591cc18b7` |
| `codex-app-icon-22.rgba` | `c8c025981e16fdb7b8ac5d9708daadbb110fed4c17b06028946b75c84c23b452` |
| `codex-app-icon-33.png` | `df7ec0619d8fb4b52a5de86ab311cd7ae91b7518205ca0b96301df298d06738a` |
| `codex-app-icon-33.rgba` | `0f2534b00cd09bf2d96872345a784cc9b5662ac7355494ad1f923f9cd95497db` |
| `codex-app-icon-44.png` | `208bab1b83dde2ae107cc4582da859c332c2247388346dfc6efa5c8668b831ba` |
| `codex-app-icon-44.rgba` | `c2fdb1f3d89b88dba07b921418f72046350355b5856fcf872af48d9da2ce13e2` |
| `codex-app-icon-104.rgba` | `14fa7db4621859ffcc79c120edb01aa782b739783d8babff6545aa86ba107a0d` |

OpenAI retains its name and marks. No permissive artwork licence is claimed, and
Eon's Apache-2.0 licence grants no rights to the artwork or trademarks. The VSIX
`extension/LICENSE.md` refers to
[OpenAI's Terms of Use](https://openai.com/policies/row-terms-of-use), and
[OpenAI's brand guidelines](https://openai.com/brand/) govern its marks.

Chosen by Lucca (`"b"`) on 2026-12-17 and approved under VEN-C30
(`eon-desk 2026-12-17 [contract-desk]`, `eon-0acni`, `EON-D3`). By Lucca's
decision of 2026-11-13, Eon uses this mark for identification only, with the art
unaltered and no implied endorsement or affiliation:

> "this is nothing for us to worry about, in practice, they add this to protect
> from people trying to use the logo for bad practices"

## OpenCode transparent mark

`assets/opencode-mark-dark.svg` and `assets/opencode-mark-light.svg` are the
unaltered transparent OpenCode logo variants from
[anomalyco/opencode](https://github.com/anomalyco/opencode), version 2.3.0,
commit `a6b15d33daf6ab7d35569f6d711fdb630b9f04e7`:

- `services/site/public/brand/files/opencode-logo-transparent-dark.svg`
- `services/site/public/brand/files/opencode-logo-transparent-light.svg`

Retrieved 2026-11-18. The dark-background variant retains `#EEEEEE` with
28% inner coverage; the light-background variant retains `#1F1F1F` with
20% inner coverage. The row uses the variant whose outer stroke contrasts
best with its background or highlight fill. No paths, colours or internal
opacity are edited, and no backing tile is added.

The complete 240×300 canvas is proportionally fitted into a transparent
square. Its height fills the square; equal horizontal padding centres it.
The 22/33/44px PNGs are rasterized directly at row size. Their RGBA files
store 8-bit premultiplied alpha; the 256px RGBA source serves other requested
sizes through the existing glyph-cache sampler.

Preparation uses librsvg 2.62.1 (`rsvg-convert`, cairo 1.18.4) and
ImageMagick 7.1.2-35 Q16-HDRI. For each MODE (`dark` or `light`):

| SIDE | SCALE | LEFT | TOP |
| --- | --- | --- | --- |
| 22 | 0.073333333333333 | 2.200000000000000 | 0 |
| 33 | 0.110000000000000 | 3.300000000000000 | 0 |
| 44 | 0.146666666666667 | 4.400000000000000 | 0 |
| 256 | 0.853333333333333 | 25.600000000000001 | 0 |

```sh
rsvg-convert --zoom=SCALE --page-width=SIDE --page-height=SIDE --left=LEFT --top=TOP --output=opencode-mark-MODE-SIDE.png opencode-mark-MODE.svg
magick opencode-mark-MODE-SIDE.png -channel RGB -fx 'u*u.a' +channel -depth 8 rgba:opencode-mark-MODE-SIDE.rgba
```

The 256px intermediate PNG is not shipped. SHA-256 values relative to `assets/`:

| File | SHA-256 |
| --- | --- |
| `opencode-mark-dark-22.png` | `79b327245fb40f98a1afe94fa6fe78b10efffeba5d8da38ca13cfe0b8f7b2fc8` |
| `opencode-mark-dark-22.rgba` | `b41492836b28f127f45ce399c8e2475c0521c13fd393b6bd70b83e4f09e1e965` |
| `opencode-mark-dark-256.rgba` | `77ded00108cd93ac0c80705643f5301292b02b5322ce8ac82ae112517f74fe42` |
| `opencode-mark-dark-33.png` | `551c9a4d42b66a4496d459f5cb58439d64d1c99ebe510bb8c748bb74de19e18e` |
| `opencode-mark-dark-33.rgba` | `5c5de890baed3c5efc0b31f3921b7c2503aded97d27d3854c62ef4bf41cdf5b1` |
| `opencode-mark-dark-44.png` | `d4e3d3e08e9f6083bea201f3817ec7091a6a2b06a4835f1ae3a6dfb7f7e535bf` |
| `opencode-mark-dark-44.rgba` | `73109b07d19a0db5024f981a0b25d083af03f1c2d124d8e6e24cc91855626bab` |
| `opencode-mark-dark.svg` | `502ff18efbef0432d8a702481669767c0738d744d18c45d6c3bd3b776d2d6a8e` |
| `opencode-mark-light-22.png` | `ce44b030fa00100bb95ab7ba5b314b1598cce7f81c1eb1a2b6792dffb0a78e92` |
| `opencode-mark-light-22.rgba` | `801a61405b0abd6195f323d771ffd7b118cf9d2f71598ade0ec79713344f3aa8` |
| `opencode-mark-light-256.rgba` | `cfb7698c5bfdff524e73bc1e2c27bdc3aedc5327c79833583b32c73732427024` |
| `opencode-mark-light-33.png` | `ef13165c815bf5e7af16f26f8f45f912134ddb4cc626cf4d9bbe18616f3b80c2` |
| `opencode-mark-light-33.rgba` | `9091179b0a0e13939cb4940be47f51681eb4ec715bbc8ec4badfd21c05c54670` |
| `opencode-mark-light-44.png` | `889caebbcbffef33f107fbd231e3ec8ebcdd9c679d8946793acaa5e02fb31041` |
| `opencode-mark-light-44.rgba` | `7b87f3c78c9275cd6284d1b3f351b9762845bb4156727fcf83daae5b35c52b4f` |
| `opencode-mark-light.svg` | `8fb1cffb7171c85d4c12a8219250f31a397e316b53e94ca14c171452eb3efed7` |

The upstream root `LICENSE` at that same commit applies:

```text
MIT License

Copyright (c) 2025 opencode

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
```

OpenCode retains its name and marks; this copyright licence does not imply
affiliation or endorsement.

## Antigravity full-color icon

`assets/antigravity-icon-full-color.svg` is the unaltered official “Icon” SVG
from [Google Antigravity's press kit](https://antigravity.google/press)
([exact asset URL](https://antigravity.google/assets/image/brand/antigravity-icon__full-color.svg)).
Retrieved 2026-11-21 (`2026-11-21T15:51:02Z`). Original SVG SHA-256:
`d775965ea1f8060538c15f758a3e22487317211fcb6051333b5e023f35aa726f`.

The complete 180×180 square SVG canvas is rasterized directly without cropping,
recolouring, padding changes, or edits (preserving its blur filters and alpha
mask). The 22px, 33px, and 44px PNGs correspond to the default 1x/1.25x, 1.5x,
and 2x Agents sidebar and attention inbox row sizes; their `.rgba` files store
8-bit premultiplied RGBA pixels, and the 256px `.rgba` raster serves other font
sizes and scales through the existing glyph-cache sampler. At draw time, Venus
renders the mark in its own supplied colours and transparency, never tinted.

Preparation uses `rsvg-convert` 2.62.3 (cairo 1.18.4) and ImageMagick
7.1.2-35 Q16-HDRI, for SIDE 22, 33, 44, and 256:

```sh
rsvg-convert --width=SIDE --height=SIDE --output=antigravity-icon-full-color-SIDE.png antigravity-icon-full-color.svg
magick antigravity-icon-full-color-SIDE.png -channel RGB -fx 'u*u.a' +channel -depth 8 rgba:antigravity-icon-full-color-SIDE.rgba
```

The 256px intermediate PNG is not shipped. SHA-256 values (paths relative to
`assets/`):

| File | SHA-256 |
| --- | --- |
| `antigravity-icon-full-color.svg` | `d775965ea1f8060538c15f758a3e22487317211fcb6051333b5e023f35aa726f` |
| `antigravity-icon-full-color-22.png` | `81561c53e96f8dafd6063b9f5f65b478275d3a6fa87c268b75090f191ee39c5a` |
| `antigravity-icon-full-color-22.rgba` | `001687cd4dc87bfec63e44a756cf53068128660759690f0e3455df9e532c4419` |
| `antigravity-icon-full-color-33.png` | `a755f374a875a39c2b94e8632e01c7dc54a6035e10f808b117b3e2023d102878` |
| `antigravity-icon-full-color-33.rgba` | `7a48f70c8609ae3a8580542fd27c8057e80ffcf22b20b7df2b01637465237293` |
| `antigravity-icon-full-color-44.png` | `a99ebbc26d064959147b883f878054defee6521403a9d02609c82f8f0794f56d` |
| `antigravity-icon-full-color-44.rgba` | `f0acdd0197e59fdf3cbc7e92105ccadcc8de1718f7b580f622e857c370f8fba2` |
| `antigravity-icon-full-color-256.rgba` | `d44c265dd84abc5a2929301fa734268250bc0ed62a2b6c8a7f652a5a9caac824` |

Google LLC retains its Antigravity name and marks. No permissive artwork licence
is claimed; Eon's Apache-2.0 licence grants no rights to Google's artwork or
trademarks. [Google Antigravity's press assets page](https://antigravity.google/press)
(read 2026-11-21) links to [Google Antigravity's Terms of Service](https://antigravity.google/terms)
(read 2026-11-21) with no permissive copyright grant. Use of Google product
icons and marks is governed by [Google's Brand Resource Center Guidance](https://about.google/brand-resource-center/guidance/),
[Product icons guidelines](https://about.google/brand-resource-center/brand-elements/#product-icons),
and [Trademark guidelines for proper usage](https://about.google/brand-resource-center/rules/)
(all read 2026-11-21), which require prior permission for product-icon use,
unaltered artwork, identifying context, and no implied endorsement or
affiliation. In Eon, the mark is shown beside the row's label in sidebar and
inbox rows—which is the program name (`Antigravity`) unless a pane pin or
record title replaces it—and never as an icon-only rail or standalone chip.

By Lucca's decision of 2026-11-13, Eon uses this mark for identification only,
with the art unaltered and no implied endorsement or affiliation:

> "this is nothing for us to worry about, in practice, they add this to protect
> from people trying to use the logo for bad practices"

## Google Gemini symbol

`assets/gemini-symbol.png` is Google's official unaltered 512×512 four-colour
transparent sRGBA PNG served on [`https://gemini.google.com/`](https://gemini.google.com/)
as `<link rel="icon" sizes="512x512">` from
`https://www.gstatic.com/lamda/images/gemini_sparkle_4g_512_lt_f94943af3be039176192d.png`
(`Last-Modified: Fri, 13 Jun 2025 21:38:00 GMT`, retrieved 2026-12-18). That
page serves only this `_lt_` PNG with no `_dk_` variant, while its sibling
`og:logo` SVG wraps a lossy JPEG in a clip path. The full 512×512 canvas is
downscaled without cropping, recolouring, or edits to 16, 20, 24, and 32px
chip sizes (1x, 1.25x, 1.5x, 2x) plus a 104px premultiplied RGBA fallback, and
Venus renders it untinted in its supplied colours and transparency.

Prepared with ImageMagick 7.1.2-23 Q16-HDRI for SIDE 16, 20, 24, 32, and 104
(the 104px intermediate PNG is not shipped):

```sh
magick gemini-symbol.png -filter Lanczos -resize "${SIDE}x${SIDE}!" -strip -define png:exclude-chunk=date,time "gemini-symbol-${SIDE}.png"
magick "gemini-symbol-${SIDE}.png" -channel RGB -fx 'u*u.a' +channel -depth 8 "rgba:gemini-symbol-${SIDE}.rgba"
```

SHA-256 values (paths relative to `assets/`):

| File | SHA-256 |
| --- | --- |
| `gemini-symbol.png` | `5e7cfecaa53f4f65a313fe89b0f389548126544a78fad8489510c70ae641a4a1` |
| `gemini-symbol-16.png` | `557fcda53d0f0636bf9dd9b8f8a1bd725ce5e9571e07ba1ac03149f872782d44` |
| `gemini-symbol-16.rgba` | `28a7eda12354aecb603b6c6d039d4f0e5c328c43ba9229946e345b7ed9f60991` |
| `gemini-symbol-20.png` | `7595dca7f25d9566b25c6b0d59ec31e687fa0a8838fffb1b7d4a68cbd7d6ae9b` |
| `gemini-symbol-20.rgba` | `f84bd2bbe54ef03251b7496347757c8eb7523f88ce71d54087d59c851850b632` |
| `gemini-symbol-24.png` | `396dda0f1a8ddc77d1088c7b08268a9442cd41e978140a0f5f65af5a68c82350` |
| `gemini-symbol-24.rgba` | `f76596d7707d58f4df78afa7ba1cac6fa987c3c0ef146c6947797bed0d24f33f` |
| `gemini-symbol-32.png` | `69dc6037637031c5300a4a06790b0ff3b11b5c3443306cd49a890c5a36448b07` |
| `gemini-symbol-32.rgba` | `80ecb9c4832f35e17743d0388d644a02f0d61e3c986d0d9811176bee072db4cb` |
| `gemini-symbol-104.rgba` | `f44fcf05a5af1a59c52fb7ba3fc68e2a964e8d919efddb7fd5d2310f8833c525` |

Google LLC retains its Gemini name and marks, and Eon's Apache-2.0 licence
grants no rights to Google's artwork or trademarks. Checked 2026-12-18:
[Google Brand Resource Center Guidance](https://about.google/brand-resource-center/guidance/),
[Product icons](https://about.google/brand-resource-center/brand-elements/#product-icons),
and [Trademark rules](https://about.google/brand-resource-center/rules/) offer
public downloads only for the Google logo and Google G, directing product-icon
downloads and approval requests to the gated Partner Marketing Hub, and publish
no public clear-space or minimum-size rule for product icons. Because no public
Gemini download is offered there, Eon uses the unaltered official PNG from
`https://gemini.google.com/`. In Eon, the symbol appears on Eon Bar Google
quota chips beside the quota reading, with hover and accessibility text naming
Google and the model group, and never on agent sidebar or inbox rows.

By Lucca's decision of 2026-11-13, Eon uses this mark for identification only,
with the art unaltered and no implied endorsement or affiliation:

> "this is nothing for us to worry about, in practice, they add this to protect
> from people trying to use the logo for bad practices"

## Lucide bot glyph

`assets/generic-agent-104.alpha` is a 104×104 8-bit alpha mask of `icons/bot.svg`
from [`lucide-icons/lucide`](https://github.com/lucide-icons/lucide) release
`1.78.0`, commit `e00b2b26350fe4dfb6f5273aa366f94974430903` (retrieved
2026-11-23). Original SVG SHA-256:
`e46fe72fc5b33d7a17b0112df85da9ded851860312e8353f4fe23d87a4ce77f5`.
Alpha mask SHA-256:
`e578a8aef86bd3289bed026f7e9c5e8cf1584f2ce9e641ac45ed8ea1f9f5d370`.
`bot` is not among Lucide's Feather-derived icons; the ISC terms below apply.

Prepared with `rsvg-convert` 2.62.3 (cairo 1.18.4) and ImageMagick 7.1.2-35 Q16-HDRI:

```sh
rsvg-convert --width=104 --height=104 --output=generic-agent-104.png bot.svg
magick generic-agent-104.png -channel A -separate -depth 8 gray:generic-agent-104.alpha
```

> ISC License
>
> Copyright (c) 2026 Lucide Icons and Contributors
>
> Permission to use, copy, modify, and/or distribute this software for any
> purpose with or without fee is hereby granted, provided that the above
> copyright notice and this permission notice appear in all copies.
>
> THE SOFTWARE IS PROVIDED "AS IS" AND THE AUTHOR DISCLAIMS ALL WARRANTIES
> WITH REGARD TO THIS SOFTWARE INCLUDING ALL IMPLIED WARRANTIES OF
> MERCHANTABILITY AND FITNESS. IN NO EVENT SHALL THE AUTHOR BE LIABLE FOR
> ANY SPECIAL, DIRECT, INDIRECT, OR CONSEQUENTIAL DAMAGES OR ANY DAMAGES
> WHATSOEVER RESULTING FROM LOSS OF USE, DATA OR PROFITS, WHETHER IN AN
> ACTION OF CONTRACT, NEGLIGENCE OR OTHER TORTIOUS ACTION, ARISING OUT OF
> OR IN CONNECTION WITH THE USE OR PERFORMANCE OF THIS SOFTWARE.

## Chromium pan cursor bitmaps (embedded through Rune)

`Yazelix/eon-rune` at commit `156ec07c4945fe575635c0c9fe0e28a6e0dd722c` embeds
11 Chromium-derived Linux autoscroll pan cursor PNGs from
`crates/rune/src/input/cursor/` (`pan_east.png`, `pan_west.png`,
`pan_north.png`, `pan_south.png`, `pan_north_east.png`, `pan_north_west.png`,
`pan_south_east.png`, `pan_south_west.png`, `pan_middle.png`,
`pan_middle_horizontal.png`, and `pan_middle_vertical.png`), derived from
Chromium's `ui/resources/cursors/pan_*.cur`
(`https://chromium.googlesource.com/chromium/src`) and enabled on Linux by
`crates/rune/src/runtime/input/autoscroll.rs`. They are covered by Chromium's
BSD 3-Clause License (from Rune's `THIRD_PARTY_NOTICES.md`):

> Copyright 2015 The Chromium Authors
>
> Redistribution and use in source and binary forms, with or without
> modification, are permitted provided that the following conditions are
> met:
>
>    * Redistributions of source code must retain the above copyright
> notice, this list of conditions and the following disclaimer.
>    * Redistributions in binary form must reproduce the above
> copyright notice, this list of conditions and the following disclaimer
> in the documentation and/or other materials provided with the
> distribution.
>    * Neither the name of Google LLC nor the names of its
> contributors may be used to endorse or promote products derived from
> this software without specific prior written permission.
>
> THIS SOFTWARE IS PROVIDED BY THE COPYRIGHT HOLDERS AND CONTRIBUTORS
> "AS IS" AND ANY EXPRESS OR IMPLIED WARRANTIES, INCLUDING, BUT NOT
> LIMITED TO, THE IMPLIED WARRANTIES OF MERCHANTABILITY AND FITNESS FOR
> A PARTICULAR PURPOSE ARE DISCLAIMED. IN NO EVENT SHALL THE COPYRIGHT
> OWNER OR CONTRIBUTORS BE LIABLE FOR ANY DIRECT, INDIRECT, INCIDENTAL,
> SPECIAL, EXEMPLARY, OR CONSEQUENTIAL DAMAGES (INCLUDING, BUT NOT
> LIMITED TO, PROCUREMENT OF SUBSTITUTE GOODS OR SERVICES; LOSS OF USE,
> DATA, OR PROFITS; OR BUSINESS INTERRUPTION) HOWEVER CAUSED AND ON ANY
> THEORY OF LIABILITY, WHETHER IN CONTRACT, STRICT LIABILITY, OR TORT
> (INCLUDING NEGLIGENCE OR OTHERWISE) ARISING IN ANY WAY OUT OF THE USE
> OF THIS SOFTWARE, EVEN IF ADVISED OF THE POSSIBILITY OF SUCH DAMAGE.
