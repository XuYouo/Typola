// The native canvas places each self-contained SVG on the surrounding text baseline.
import { mathjax } from '@mathjax/src/mjs/mathjax.js';
import { TeX } from '@mathjax/src/mjs/input/tex.js';
import { SVG } from '@mathjax/src/mjs/output/svg.js';
import { liteAdaptor } from '@mathjax/src/mjs/adaptors/liteAdaptor.js';
import { RegisterHTMLHandler } from '@mathjax/src/mjs/handlers/html.js';
import { MathJaxTexFont } from '@mathjax/mathjax-tex-font/mjs/svg.js';
import { SvgMtable } from '@mathjax/src/mjs/output/svg/Wrappers/mtable.js';
import { StyleJsonSheet } from '@mathjax/src/mjs/util/StyleJson.js';
import { RANGES } from '@mathjax/src/mjs/core/MmlTree/OperatorDictionary.js';
import '@mathjax/src/mjs/input/tex/ams/AmsConfiguration.js';
import '@mathjax/src/mjs/input/tex/newcommand/NewcommandConfiguration.js';
import '@mathjax/src/mjs/input/tex/boldsymbol/BoldsymbolConfiguration.js';
import '@mathjax/src/mjs/input/tex/braket/BraketConfiguration.js';
import '@mathjax/src/mjs/input/tex/cancel/CancelConfiguration.js';
import '@mathjax/src/mjs/input/tex/mathtools/MathtoolsConfiguration.js';
import '@mathjax/src/mjs/input/tex/mhchem/MhchemConfiguration.js';
import '@mathjax/src/mjs/input/tex/textmacros/TextMacrosConfiguration.js';

// Upright text fallback for Han, Kana and Hangul inside mixed equations.
// Leave symbols and punctuation in MathJax's normal operator dictionary.
for (const range of RANGES) {
    if ([0x2e80, 0x3040, 0xf900, 0x20000].includes(range[0])) range[3] = 'mtext';
}
const hangul = RANGES.find(range => range[0] <= 0xac00 && range[1] >= 0xd7a3);
if (hangul) {
    const [start, end, texClass] = hangul;
    RANGES.splice(RANGES.indexOf(hangul), 1, [start, 0xabff, ...hangul.slice(2)],
        [0xac00, 0xd7a3, texClass, 'mtext'], [0xd7a4, end, ...hangul.slice(2)]);
}
const adaptor = liteAdaptor();
RegisterHTMLHandler(adaptor);

// A GPUI inline object has intrinsic dimensions, including for AMS tables.
// The HTML SVG output otherwise creates percentage-width roots for some arrays.
class CanvasSVG extends SVG {
    createRoot(wrapper) {
        const { h, d, w } = wrapper.getOuterBBox();
        return this.createSVG(h, d, w);
    }
}
const output = new CanvasSVG({
    fontData: MathJaxTexFont, fontCache: 'local', localID: 'z',
    linebreaks: { inline: false }, displayOverflow: 'overflow',
});

// MathJax normally puts array rules (including frame fill and line widths)
// in the page stylesheet. A standalone native SVG must carry those rules.
const tableStyle = new StyleJsonSheet(SvgMtable.styles).cssText;

globalThis.typesetFormula = (source, display) => {
    // Each editable formula owns its macro and equation-label environment.
    const input = new TeX({
        packages: ['base', 'ams', 'newcommand', 'boldsymbol', 'braket', 'cancel',
            'mathtools', 'mhchem', 'textmacros'],
        maxBuffer: 16 * 1024,
        formatError(_jax, error) { throw error; },
    });
    const doc = mathjax.document('', { InputJax: input, OutputJax: output });
    const container = doc.convert(source, { display, em: 16, ex: 8, containerWidth: 1280 });
    const svg = adaptor.tags(container, 'svg')[0];
    const [, top, width, height] = adaptor.getAttribute(svg, 'viewBox').split(/\s+/).map(Number);
    adaptor.setAttribute(svg, 'width', String(width));
    adaptor.setAttribute(svg, 'height', String(height));
    if (adaptor.tags(svg, 'g').some(g => adaptor.getAttribute(g, 'data-mml-node') === 'mtable')) {
        adaptor.append(svg, output.svg('style', {}, [adaptor.text(tableStyle)]));
    }
    return [adaptor.outerHTML(svg), width / 1000, -top / 1000, (height + top) / 1000];
};
