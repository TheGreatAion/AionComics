# Kilo 89 and Advanced Guided View

I spent a lot of time trying to perfect Standard Guided View in AionComics. Whenever I came across a page where it got the panels wrong, I'd go back and either tweak one of the existing rules or write a new one.

## How does Standard Guided View work?

Say you have six panels on a page, all separated by white space. That space is called the gutter. If you took the paint bucket tool and clicked on the white margin, you'd fill in the space around all six panels in one click.

That's essentially how Standard Guided View starts. It checks the edges of the page to see whether the gutters are light or dark, follows them inward and treats each enclosed area as a potential panel.

Now, what happens if a speech balloon extends from one panel into the next? As far as that first rule is concerned, you have one big panel. So I added a rule to look for borders on either side of the gutter. If enough of the gutter is still visible, Standard Guided View can separate the two panels even if the gutter runs diagonally.

Then you have pages where the artwork goes all the way to the edge. If there's no gutter to follow from the outside, Standard Guided View looks for straight lines of white or black separating the panels.

And if the artist draws two smaller panels on top of a larger scene, where exactly is the gap between the three? There isn't one. So if neither of the first two approaches works, Standard Guided View looks for the frames the artist drew around the panels themselves.

Eventually, I hit a plateau. I kept adding rules, but I was stuck at 66.5% accuracy. Out of 433 pages from my comic and manga library, Standard Guided View got 288 right.

So what do you do in that situation?

Well, I built and trained my own neural network to find the panels on a page. I called it Kilo 89.

When you turn on Advanced Guided View, Kilo replaces the rule set I spent all that time trying to perfect.

## How much of a difference did it make?

On those same 433 pages, Advanced Guided View got 405 right (93.5%). That's 117 more pages than Standard Guided View.

Now, what do I mean by getting a page right? If there are six panels on a page and the model finds five of them, as far as I'm concerned it got the page wrong. The same applies if it finds all six and decides that a seventh panel exists somewhere in the artwork.

Put another way, Standard Guided View made at least one mistake on 145 pages. Advanced Guided View made a mistake on 28.

## Where does Kilo rank?

I tested Kilo against five publicly available models on those same 433 pages and on an additional 150 pages I picked because earlier detectors disagreed on them or the panels had open borders.

Kilo came in first on both sets. RF-DETR came in second, getting 50 fewer pages right on the main set and 17 fewer on the harder one.

| Detector | Main set (433) | Hard set (150) | Main set, panel locations checked (365) |
| --- | ---: | ---: | ---: |
| Kilo 89 | 405 (93.5%) | 105 (70.0%) | 337 (92.3%) |
| RF-DETR | 355 (82.0%) | 88 (58.7%) | 300 (82.2%) |
| Magi v1 | 334 (77.1%) | 47 (31.3%) | 276 (75.6%) |
| BDReader | 326 (75.3%) | 67 (44.7%) | 273 (74.8%) |
| Inkwell | 320 (73.9%) | 56 (37.3%) | 266 (72.9%) |
| YOLO26n | 150 (34.6%) | 20 (13.3%) | 123 (33.7%) |

The last column covers the 365 pages from the main set where I checked both the number of panels and their locations. I left out full-page art and pages where I only checked the count.

## What did the models miss?

Page 27 is an example of the layout I mentioned earlier, with two smaller panels drawn right on top of a larger scene.

![Reference and predicted panel layouts. Kilo finds all five panels on page 27 and misses one on page 100. RF-DETR misses one on page 27 and finds all six on page 100.](images/panel-examples.png)

What's interesting to me about page 27 is that the panel RF-DETR missed is by far the largest panel on the page. It picked up both of the smaller panels superimposed on it and missed the entire scene behind them. Kilo was the only one of the six models to get this page right.

Now look at the bottom of page 100. Kilo grouped the last two panels together. In this case, RF-DETR was the only one to get the page right.

Of the 433 pages, there were 61 that Kilo got right and RF-DETR got wrong, and 11 where the reverse was true. You can look up both examples in the [page-by-page results](panel-results.csv). I used the actual panel coordinates to draw the diagrams and left out the artwork.

## How does Advanced Guided View work?

For Advanced Guided View, I trained Kilo on examples of comic and manga pages with the panels marked out. On page 27, it picked out the two smaller panels and the larger scene behind them, even though there's no gap between the three.

```mermaid
flowchart LR
    A[Comic page] --> B[Kilo finds panel boxes]
    B --> C[AionComics sets the reading order]
    C --> D[Guided View frames each panel]
```

Both versions use the same rules to put the panels in reading order, going left to right or right to left depending on how you're reading the book. If a panel is slanted and Standard Guided View finds a matching outline, Advanced Guided View can still use that outline to dim the artwork around the panel.

Kilo can mistake a line in the artwork for a panel border, miss a smaller panel inside a larger one, or group two panels together when there's no border separating them. Very tall strips are also an issue since the entire strip has to be scaled down to fit the model.

If you come across a page like this, press E to adjust the panels or change their order. Your saved edits always take priority.

## How I tested the models

I used the same 583 PNGs for all six models and resized them according to each model's requirements. For Kilo, I used the results AionComics saved for the main set and ran the detection helper directly for the harder set.

I scored the panels before making any manual corrections. Reading order, the shape of the spotlight, text and speech balloons had no bearing on the score.

- Of the 433 pages in the main set, 283 read left to right and 150 read right to left. I checked panel locations on 365 pages. On 51, the entire page should be shown at once. On the remaining 17, I only checked the panel count.
- Of the 150 pages in the hard set, I checked panel locations on 145. The other five should be shown in their entirety. I left all 150 out of Kilo's final training run, although I had used other pages from many of the same books in earlier rounds of training.

I used one answer key per page. Wherever I marked panel locations, each panel had to match a separate box the model found, with no boxes left over. The area the two boxes shared had to be at least 60% of the total area they covered together. This is called intersection over union (IoU).

For full-page art, I accepted either no boxes or one box covering at least 60% of the page.

### How much did my own judgment affect the results?

I used both sets to compare versions of Kilo during development. On a lot of these pages I started with suggested boxes, which may have influenced what I accepted as the correct layout.

During my last review I went back to eight pages Kilo got wrong and changed the answer key for seven of them. The obvious issue here is that I only revisited pages Kilo got wrong, which favored Kilo.

So I scored all six models against both versions of the answer key. Before the changes, Kilo got 398 out of 433 right and RF-DETR got 352. Afterward, they got 405 and 355 respectively. Kilo ranked first either way.

### What if I changed the settings for the other models?

The lower you set a model's confidence cutoff, the more boxes it keeps. I tried 19 cutoffs for each public model, from 0.05 to 0.95 in steps of 0.05. I took each model's best result on each set, even if that meant using two different cutoffs for the same model. I left Kilo at 0.50 throughout.

RF-DETR still came the closest, with 358 out of 433 and 91 out of 150.

You can check the totals in the [CSV file](panel-results.csv). A 1 means the model got the page right and a 0 means it got it wrong. The last six columns show the main set before my final review.

These are the results I got on my own library. Yours may vary depending on what you read. I've kept the artwork and book titles private, so you can't rerun this exact test from the CSV alone.

<details>
<summary>Models and test settings</summary>

| Detector and version | Input in pixels | Confidence cutoff |
| --- | --- | ---: |
| [Kilo 89](../scripts/build-panels-worker.mjs) | 1,536 long side | 0.50 |
| [RF-DETR Medium by forkger](https://huggingface.co/forkger/manga-panel-rfdetr/tree/4affe8220ac7869e8b0ae9469364147ab9e7d7a5) | 576 × 576 | 0.40 |
| [Magi v1](https://huggingface.co/ragavsachdeva/magi/tree/15ad498ad45093ad3b833d625728220c6309ad99) | 800 short side, up to 1,333 long side | 0.20 |
| [BDReader YOLOv13n](https://huggingface.co/Gunnm92/comic-panel-bubble-detection-yolo13n/tree/891e15bc042279aab8718861e514805ec2dd23bd) | 1,024 × 1,024 | 0.25 |
| [Inkwell YOLOv8n](https://huggingface.co/cedarrapidsboy/inkwell-panel-models/tree/fa7afba52ba7dc7b0840c7702b767972b5e17a9b) | 640 × 640 | 0.25 |
| [Manga Panel and Text Detector YOLO26n](https://huggingface.co/leoxs22/manga-panel-detector-yolo26n) | 1,024 × 1,024 ONNX export | 0.25 |

I kept only panel detections and clipped each box to the page. For the three YOLO models I resized each page proportionally and added padding. I used non-maximum suppression at 0.70 IoU for Inkwell and BDReader. YOLO26 returned the final detections directly.

For RF-DETR I resized the pages to a square, used ImageNet normalization and took the panel score from channel 1. For Magi I converted the pages to grayscale and then back to RGB. I skipped Magi's reading order step after it stalled on one page. That step only sorts the boxes.

The RF-DETR model by forkger and the YOLO26 model by Leandro Narosky were trained on [Manga109-s](https://huggingface.co/datasets/hal-utokyo/Manga109-s). I used the [ONNX export of YOLO26](https://huggingface.co/mednasserallah/manga-panel-detector-yolo26n-onnx/tree/f6b7f3cb2bada1ec7d8b16501f9c984890811445). I only used these five public models for testing.

</details>

## How I built Kilo 89

I started with Torchvision's ImageNet weights for the [ConvNeXt Tiny](https://docs.pytorch.org/vision/stable/models/generated/torchvision.models.convnext_tiny.html) image encoder. I trained earlier versions on generated layouts and real pages, including pages where multiple detectors agreed on the layout. For the final training run I used 1,126 pages I checked by hand and trained the model for 5,600 steps.

Kilo looks at the same page at several scales and proposes a series of rectangles. It refines each rectangle in two passes by comparing it with its neighbors.

The [detection helper](../src-tauri/panels-worker/src/main.rs) keeps boxes that score at least 0.50, cover at least 0.4% of the page and span at least 1% of its width and height. If two boxes overlap by more than 0.50 IoU, it keeps the one with the higher score.

The original model was about 160 MiB. I got it down to 29.45 MiB by packing the matrix weights into 4 bits and the convolution weights into 8 bits. The version I used for all the comparisons above is the same compressed ONNX model that's included in the Windows installer.

## How do I use it?

If you installed AionComics using the Windows installer, go to Settings › Guided View and turn on Advanced Guided View. It's off by default. Open a book and press V. The portable version uses Standard Guided View.

Everything runs offline on your PC. The [reader](../src-tauri/src/panelmodel.rs) runs Kilo in a separate process, saves the results locally and closes that process after a minute of inactivity. If Kilo is still starting up or taking too long, Standard Guided View can handle the page you're on while Kilo works ahead.

On an NVIDIA GeForce RTX 2080 SUPER, the median time it took AionComics to return the panels for a page was 352 ms across the 433 pages in the main set. I used ONNX Runtime with DirectML at 1,536 pixels on the long side for the scores above. If AionComics falls back to the CPU, it uses 1,280 pixels and can take longer.

The installer includes the ONNX Runtime and DirectML licenses and third-party notices in `panels/LICENSES.txt`. The [build script](../scripts/build-panels-worker.mjs) lists the checksums for the exact model and runtime files I used.

## Can I use Kilo 89 in my own project?

For now, I'm only making Kilo 89 available for use within AionComics. If you want to use it in another app or distribute the weights, you'll need my written permission first. The [model terms](../KILO89-LICENSE.txt) are also included in the installer.
