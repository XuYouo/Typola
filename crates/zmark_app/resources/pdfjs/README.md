# PDF.js distribution

`pdfjs-6.2.108.zip` contains the runtime files from [Mozilla’s PDF.js 6.2.108 legacy distribution](https://github.com/mozilla/pdf.js/releases/download/v6.2.108/pdfjs-6.2.108-legacy-dist.zip). The upstream ZIP has SHA-256 `8a755d53627d10e2d43fb4d4406092debe5911150ddbed78f77ed59e34235bbf`. The packaged archive omits source maps, the sample PDF, and directory entries. It retains the worker, fonts, character maps, localization, codecs, and upstream licenses.

The local reader serves these files and adds `reader.js` and `reader.css` to the stock viewer page for live reload and SyncTeX.
