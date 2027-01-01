# Kinds of Nut

Date 2027-01-01. The code is in [`NutKind.swift`](../ios/app/NutKind.swift).

## Which proposals became kinds

Niko supplied five image sheets with 16 bodies. Each body was cut out,
reduced to 30 pixels, and compared with the others. The number is the mean
color distance to the nearest other body. A low number means that two Nuts
look the same in the title bar.

| Proposal | Nearest | Distance | Decision |
| --- | --- | --- | --- |
| Pistachio | ginkgo | 42 | Use. The only green shell. |
| Acorn | wrinkled walnut | 41 | Use. The cap changes the outline. |
| Peanut | ginkgo | 36 | Use. The only body with a waist. |
| Almond | beechnut | 32 | Use. |
| Hazelnut | beechnut | 32 | Use. |
| Pecan | wrinkled walnut | 30 | Use. |
| Coconut | wrinkled walnut | 27 | Use. Hair breaks the outline. |
| Cashew | ginkgo | 26 | Use. The only bent body. |
| Brazil nut | wrinkled walnut | 44 | Later. It reads as a dark cashew. |
| Chestnut | hazelnut | 36 | Later. It has the same parts as the hazelnut. |
| Macadamia | cashew | 32 | Later. The crease makes it look like a peach. |
| Beechnut | wrinkled walnut | 31 | No. It is between almond and hazelnut. |
| Wrinkled walnut | coconut | 27 | No. Walnut has a shape, and wrinkles cross the face. |
| Pine nut | ginkgo | 14 | No. |
| Ginkgo | pine nut | 14 | No. |

The sixteenth body is the current walnut. The names of the beechnut and the
ginkgo are guesses, because the sheets have no labels.

## Why shells are paths and not images

- The app already draws the face and moves the arms and the leaf. In the
  images these parts are fixed.
- The dark outlines of the walnut and the chestnut merge with the dark
  background. An automatic cutout damaged both.
- One face serves each kind. A kind only says where the face goes and how
  large it is.

## Proportions

On 2027-01-01 Niko found the Nuts stubby. In the sheets the bodies are
narrower than in the first drawings, and they stand on visible legs. Each
shell path fills a square of 165 points. `NutBody` makes it 8% lower and
scales the width by a factor for each kind, from 0.76 (peanut) to 0.86
(hazelnut). Lines keep their width. Change the factor before you redraw a
path. An avatar has no legs, so its body is 8% larger and sits on the
shadow.

## How a file stores its kind

Bytes 8 to 10 of `_nut.appearance` hold `6b6e` and the number of the kind.
A file without this mark is a walnut, so Nuts from before the kinds do not
change. The chance that a random value has the mark is 1 in 65,536. An app
without kinds draws a walnut. Do not change the order of the cases in
`NutKind`, because files store the number.

A person chooses the kind once, at the hatch. Niko decided this on
2027-01-01, so the app has no control that changes it later.

## Open questions

- Should the terminal say the kind?
