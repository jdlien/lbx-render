# Changelog

Until 1.0, a new minor version can change the interface.

## 0.12.6
- Tape that's too wide or too narrow for the label's printer is replaced by the nearest that it takes, as in P-touch Editor. For example, 24 mm on a PT-1230PC becomes 18 mm.
- A file without a list of objects is refused, as P-touch Editor does. It was drawn as an empty label, without a warning.
- Needs roxmltree 0.21.3 or later. Older versions crash on elements nested deeply.

## 0.12.5
- Files made to take up a lot of time or memory are refused early: with more than 100 attributes on one element, more than 50 namespaces, or paper smaller than 1 mm.
- A drawing holds at most 64 MB of pictures, and 8 MB of emoji. What goes past that is left out, with a warning.
- Flags side by side are drawn. They were boxes.
- `lbx2svg` refuses to make pictures of more than 200 million pixels.

## 0.12.4
- Letters that a font lacks come from the font P-touch Editor takes for that script, where there is one. On Windows and Linux, Thai and the scripts of India were missing.
- Emoji are pictures, in greys when printed. Your own fonts can supply them through `FontSource::find_emoji`.
- Lines break beside Chinese, Japanese and Korean letters, and in Thai and similar scripts.
- Wrapped text breaks where P-touch Editor breaks it far more often: a space has to fit on the line, too.
- Text along a curve takes letters from other fonts as well.
- Accents and marks stay with their letter when letters are spaced out, and sit at the right height.

## 0.12.3
- Hebrew and Arabic come out in the right order, also in a line with Latin words and numbers. A number could be drawn backwards, or on the wrong side of a word. Lines start at the left, as in P-touch Editor.
- Different scripts in one text are shaped separately, so Arabic letters join next to Latin ones.
- If a font lacks some letters of a script, one other font supplies all of them, where there's one that can.

## 0.12.2
- Letters that a font lacks, such as Ω in Helsinki, come from another font. They were empty boxes, or nothing at all. The new warning `LettersReplaced` names both fonts, and `LettersMissing` is only for letters found nowhere.
- `Label::texts` gives a label's words in reading order: text, dates, and what barcodes say.
- `FontSource::find_letter` is where your own fonts can supply single letters. Without it, `find_other` is asked.

## 0.12.1
- Labels with an automatic length are as long as what's on them. They were as long as the file says, which is often a whole metre. `Paper::auto_length` tells which labels those are, and `Drawing` has the real size.
- UPC-E and ISBN codes take one or two more bars' room, as in P-touch Editor. That moves them a little if they aren't fixed at the left.

## 0.12.0
- Without P-touch Editor, Nimbus Sans stands in for Helsinki, not Arial. It's closer, and comes with the crate: 56 KB, as the feature `nimbus`, on by default. The fonts are under the SIL Open Font License.
- `FontSource::find_other` can give another substitute for letters the first one lacks.

## 0.11.1
- Stand-ins for Helsinki are no longer kerned, so letters land where Helsinki's do.

## 0.11.0
- Text along a circle or an ellipse.

## 0.10.0
- POSTNET and Intelligent Mail.
- Documentation for every public type.
- Automatic tests on macOS, Windows and Linux.

## 0.9.0
- Arrowheads are drawn. Before, they were left out without a warning.
- Letters with an outline, shadow or surround are closer to P-touch Editor's in print.
- QR codes keep their clear margin whatever the label says.
- `tests/made`: 167 labels made up for testing, with P-touch Editor's prints of them.
- Smaller: only the picture decoders that labels need. TIFF is the feature `tiff`, on by default.

## 0.8.0
- PDF417, standard and truncated.
- Barcodes sit where the label anchors them in their box.

## 0.7.1
- Plainer comments. No changes to the code.

## 0.7.0
- DataMatrix.
- A backslash in the data of a barcode starts an escape, as in P-touch Editor. QR codes and Code 128 used to hold the backslash itself.
- Landscape labels no longer have their left and right margins swapped.

## 0.6.0
- Dates and times. `Label::to_svg_at` takes the current time, and `Drawing::shows_now` says if it was used.
- Text that shrinks to its box starts from its original size.

## 0.5.1
- Borders and clip art on Windows.
- Tables, characters and all dot patterns.

## 0.5.0
- Borders, clip art and symbols, where P-touch Editor is installed.
- Turned objects.

## 0.4.0
- Barcodes: Code 128, GS1-128, Code 39, Codabar, ITF, EAN, UPC, ISBN and the parcel code.

## 0.1.0 to 0.3.0
- Text, shapes, pictures and QR codes.
