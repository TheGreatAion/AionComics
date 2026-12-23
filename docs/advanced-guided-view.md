# Kilo 89 and Advanced Guided View

Kilo 89 finds the panels on a comic or manga page so AionComics can take you through them one at a time. It runs on your PC and works offline.

**Kilo ranked first among six detectors on both AionComics test sets.** It passed **405 of 433 pages (93.5%)** on the main set, 50 more than the next model, RF-DETR. On the hard set it passed **105 of 150 pages (70.0%)**, 17 more than RF-DETR.

## How the six models compared

A missed panel can skip part of a story. An extra box can make the reader stop twice on the same picture. That’s why we count pages that passed every check. A page with five correct boxes and one missing panel gets no credit.

| Detector | Main set (433) | Hard set (150) | Main pages with boxes (365) |
| --- | ---: | ---: | ---: |
| **Kilo 89** | **405 (93.5%)** | **105 (70.0%)** | **337 (92.3%)** |
| RF-DETR | 355 (82.0%) | 88 (58.7%) | 300 (82.2%) |
| Magi v1 | 334 (77.1%) | 47 (31.3%) | 276 (75.6%) |
| BDReader | 326 (75.3%) | 67 (44.7%) | 273 (74.8%) |
| Inkwell | 320 (73.9%) | 56 (37.3%) | 266 (72.9%) |
| YOLO26n | 150 (34.6%) | 20 (13.3%) | 123 (33.7%) |

The last column leaves out full-page art and pages where only the count was checked. This comparison covers five publicly available models and Kilo on one private library. Results may differ on other collections.

## Two pages where the models disagreed

Kilo passed 61 main pages that RF-DETR missed. RF-DETR passed 11 that Kilo missed.

On **page 27**, Kilo found the large scene behind two smaller panels. RF-DETR found both smaller panels but missed the scene. On **page 100**, RF-DETR found all three panels in the bottom row. Kilo joined the last two.

![Reference and predicted panel layouts. Kilo finds all five panels on page 27 and misses one on page 100. RF-DETR misses one on page 27 and finds all six on page 100.](images/panel-examples.png)

These diagrams use the measured boxes without the artwork. Page numbers refer to the [main set in the results file](panel-results.csv).

## From a page to a reading path

Standard Guided View looks for gaps, lines and drawn frames. When a close-up sits on top of a larger scene, there may be no gap to follow. Kilo looks for both pictures at once. It can give each one its own box, even where they overlap.

```mermaid
flowchart LR
    A[Comic page] --> B[Kilo finds panel boxes]
    B --> C[AionComics sets the reading order]
    C --> D[Guided View frames each panel]
```

The reader decides which panel comes next. It can read a row from left to right or reverse it for manga. If the standard detector finds a matching slanted frame, the reader can use that outline to dim the art around it.

**Where it struggles.** Kilo can mistake a line in the artwork for a border, miss an inset, or join two borderless panels. Very tall strips lose detail when the entire image shrinks to fit the model. Press **E** to adjust the boxes or their order. Your saved edits take priority.

## How the comparison works

We ran the six detectors on the same PNGs from one private comics and manga library. Each model used its own input size. We reused the app’s saved Kilo detections for the main set and ran its helper on the hard set. We scored panel locations before any manual edits, without scoring reading order, spotlight shapes, text or speech balloons.

- **Main set, 433 pages.** There are 283 left-to-right pages and 150 right-to-left pages. On 365 pages, every reference panel must match a different prediction, with no extras. On 51 pages the right choice is to show the whole page. The remaining 17 have a verified count only.
- **Hard set, 150 pages.** These came from disagreements between earlier detectors and pages with open borders. They include 145 pages with boxes and five whole pages. They were left out of Kilo’s final training run, though earlier training included other pages from many of the same books.
- **Matching.** The area shared by two boxes must cover at least 60% of their combined area (intersection over union, or IoU). A single box covering at least 60% of the page counts as showing the whole page, as does returning no boxes. We use one reference answer per page.

We used these sets to compare versions during development. Reviewers also started with suggested boxes on many pages. The results describe this library and its reading preferences. Other collections, particularly manga-only collections, may give a different ranking.

### Does the lead hold up?

**Before the last review**, Kilo scored 398/433 and RF-DETR scored 352/433. During that review, the library owner reconsidered eight pages Kilo had missed and changed seven answers. This favored Kilo. We scored all six detectors against both versions. Kilo placed first with either one.

**Changing the confidence cutoff** can make a detector keep more or fewer boxes. We tried 19 cutoffs for each public model, from 0.05 to 0.95 in steps of 0.05. Even choosing the best result after scoring each set, the highest public scores were 358/433 and 91/150, both from RF-DETR. Kilo used its usual 0.50 cutoff throughout.

The [page-by-page results (CSV)](panel-results.csv) list each page by number within its set. A 1 means a pass and a 0 means a miss. The last six columns show the main set before the review. You can check the totals and compare which pages each detector got right. The images and book names stay private, so others can’t rerun this exact test.

<details>
<summary><b>Models and test settings</b></summary>

| Detector and version | Input in pixels | Confidence cutoff |
| --- | --- | ---: |
| [Kilo 89](../scripts/build-panels-worker.mjs) | 1,536 long side | 0.50 |
| [RF-DETR Medium by forkger](https://huggingface.co/forkger/manga-panel-rfdetr/tree/4affe8220ac7869e8b0ae9469364147ab9e7d7a5) | 576 × 576 | 0.40 |
| [Magi v1](https://huggingface.co/ragavsachdeva/magi/tree/15ad498ad45093ad3b833d625728220c6309ad99) | 800 short side, up to 1,333 long side | 0.20 |
| [BDReader YOLOv13n](https://huggingface.co/Gunnm92/comic-panel-bubble-detection-yolo13n/tree/891e15bc042279aab8718861e514805ec2dd23bd) | 1,024 × 1,024 | 0.25 |
| [Inkwell YOLOv8n](https://huggingface.co/cedarrapidsboy/inkwell-panel-models/tree/fa7afba52ba7dc7b0840c7702b767972b5e17a9b) | 640 × 640 | 0.25 |
| [Manga Panel and Text Detector YOLO26n](https://huggingface.co/leoxs22/manga-panel-detector-yolo26n) | 1,024 × 1,024 ONNX export | 0.25 |

We clipped predictions to the page and kept only panels. The three YOLO models used proportional resizing with padding. Inkwell and BDReader used non-maximum suppression at 0.70 IoU. YOLO26 returned final detections. RF-DETR used a square resize, ImageNet normalization and the panel score from channel 1. Magi used grayscale pages converted back to RGB. We skipped Magi’s reading-order step after it stalled on one page. This step only sorts the boxes.

The RF-DETR model by forkger and the YOLO26 model by Leandro Narosky were trained on [Manga109-s](https://huggingface.co/datasets/hal-utokyo/Manga109-s). We used the [ONNX export of YOLO26](https://huggingface.co/mednasserallah/manga-panel-detector-yolo26n-onnx/tree/f6b7f3cb2bada1ec7d8b16501f9c984890811445). The five comparison models were used only for testing.

</details>

## How Kilo was built

Kilo 89 is a panel detector for AionComics. Its [ConvNeXt Tiny](https://docs.pytorch.org/vision/stable/models/generated/torchvision.models.convnext_tiny.html) image encoder started with Torchvision’s ImageNet weights. Earlier versions learned from generated layouts and real pages, including pages where multiple detectors agreed. The final training run used **1,126 manually checked pages** over 5,600 training steps.

The network looks at the page at several scales and proposes rectangles. Two rounds of refinement compare each candidate with its neighbors. The [detection helper](../src-tauri/panels-worker/src/main.rs) keeps boxes with a score of at least 0.50. Each must cover at least 0.4% of the page and span at least 1% of its width and height. Where two predictions overlap by more than 0.50 IoU, the helper keeps the higher score.

The installer includes a **29.45 MiB ONNX model**. Packing the matrix weights into 4 bits and the convolution weights into 8 bits brings it down from about 160 MiB. The comparison uses this compressed version.

## Running on your PC

In the Windows installer build, turn on **Settings › Guided View › Advanced Guided View**, then press **V** while reading. The option is off by default. The portable copy uses standard Guided View.

Panel detection works offline. The [reader](../src-tauri/src/panelmodel.rs) runs the model in a separate process, saves results locally and closes the helper after a minute of inactivity. If the model is starting up or running slowly, the standard detector can cover the current page while Kilo works ahead.

On an NVIDIA GeForce RTX 2080 SUPER, the median time for the app to return panels across the 433 main pages was **352 ms**. The helper uses ONNX Runtime with DirectML at 1,536 pixels on the long side. The CPU fallback uses 1,280 pixels and can be slower. Kilo’s scores above use the graphics card settings.

The installer includes the ONNX Runtime and DirectML licenses and third-party notices in `panels/LICENSES.txt`. The [build script](../scripts/build-panels-worker.mjs) identifies the exact model and runtime files by checksum.
