use zmark_core::live::{
    chunk_ranges, project, project_fragment, Alignment, LineKind, LiveLine, Script,
};

fn visible(line: &LiveLine) -> String {
    line.glyphs.iter().map(|g| g.text.as_str()).collect()
}

#[test]
fn nested_cjk_emphasis_keeps_each_trait_and_its_source() {
    let text = "**粗体与 *斜体* 和 [链接](https://example.org)** `*原样*`";
    let lines = project(text);
    let line = &lines[0];
    assert_eq!(visible(line), "粗体与 斜体 和 链接 *原样*");
    for g in &line.glyphs {
        assert_eq!(text.chars().nth(g.source.start), g.text.chars().next());
    }
    let italic = line.glyphs.iter().find(|g| g.text == "斜").unwrap();
    assert!(italic.style.bold && italic.style.italic);
    let link = line.glyphs.iter().find(|g| g.text == "链").unwrap();
    assert!(link.style.bold);
    assert_eq!(link.style.link.as_deref(), Some("https://example.org"));
    assert!(
        line.glyphs
            .iter()
            .find(|g| g.text == "原")
            .unwrap()
            .style
            .code
    );
}

#[test]
fn chunked_document_matches_whole_document_at_blank_lines() {
    for text in [
        "---\ntitle: *原样*\n---\n\n正文\n\n---\n\n分隔线",
        "3. 一\n\n4. 二\n\n   第二段\n\n## 下一节",
        "> ```md\n> [toc]\n> ```\n\n正文",
        "见[说明][ID]，另有脚注[^a]。\n\n[id]: https://example.org\n\n[^a]: 附注",
        "首段\n\n| 列一 | 列二 |\n|---|---:|\n| 短行 |\n| A | B |",
    ] {
        let lines: Vec<_> = text.split('\n').map(str::to_owned).collect();
        let projected: Vec<_> = chunk_ranges(&lines)
            .into_iter()
            .flat_map(|r| project_fragment(&lines[r.clone()].join("\n"), r.start == 0))
            .collect();
        assert_eq!(projected, project(text), "{text}");
    }
    let lines = project("见[说明][ID]\n\n[id]: https://example.org");
    assert_eq!(
        lines[0].glyphs[1].style.link.as_deref(),
        Some("https://example.org")
    );
    assert_eq!(visible(&lines[2]), "[id]: https://example.org");
}

#[test]
fn math_entities_and_scripts_retain_source_offsets() {
    let lines = project("甲 $你好$ `$x$` &amp; H~2~O 和 x^2^\n\n$$\n\\frac{1}{2}\n$$");
    let math = &lines[0].math;
    assert_eq!(math.len(), 1);
    assert_eq!(math[0].source, 2..6);
    assert_eq!(math[0].tex.as_ref(), "你好");
    let two: Vec<_> = lines[0]
        .glyphs
        .iter()
        .filter(|g| g.text == "2")
        .map(|g| g.style.script)
        .collect();
    assert_eq!(two, [Script::Sub, Script::Super]);
    assert_eq!(
        lines[0]
            .glyphs
            .iter()
            .find(|g| g.text == "&")
            .unwrap()
            .source
            .len(),
        5
    );
    assert!(lines[2].math[0].display);
    assert_eq!(lines[2].math[0].lines_after, 2);
    assert_eq!(lines[4].math[0].lines_before, 2);
}

#[test]
fn table_alignment_and_literal_code_follow_the_parser() {
    let lines = project("| 左 | 中 | 右 |\n|:---|:---:|---:|\n| 甲 |\n| 乙 | 丙 | 丁 |");
    assert_eq!(
        &*lines[2].alignments,
        &[Alignment::Left, Alignment::Center, Alignment::Right]
    );
    assert_eq!(lines[2].cells.len(), 3);
    assert_eq!(lines[3].cells.len(), 3);
    let lines = project("> ````md\n> [toc]\n> ```\n> ````");
    assert_eq!(lines[1].kind, LineKind::Code);
    assert_eq!(visible(&lines[1]), "[toc]");
    assert_eq!(visible(&lines[2]), "```");
    assert_eq!(lines[3].kind, LineKind::Fence);
    assert!(project("****")[0].stops().contains(&2));
}
