The Markdown canvas embeds MathJax 4.1.3 and its TeX SVG font. The QuickJS worker loads the compressed bundle on first use. The app needs neither Node nor a network connection. Each formula has its own TeX macro scope. AMS, mathtools and mhchem are linked at build time.

To refresh the embedded resource, copy `renderer.js` to an empty temporary directory and run the following commands there. Copy the resulting gzip back alongside the source and review the notices whenever changing a dependency.

```sh
npm install --ignore-scripts --no-audit --save-exact @mathjax/src@4.1.3 @mathjax/mathjax-tex-font@4.1.3 mhchemparser@4.2.1 esbuild@0.27.4
./node_modules/.bin/esbuild renderer.js --bundle --platform=browser --target=es2022 --minify --legal-comments=inline '--alias:#default-font/svg/default.js=@mathjax/mathjax-tex-font/mjs/svg/default.js' --outfile=renderer.min.js
gzip -9 -n -c renderer.min.js > renderer.js.gz
```
