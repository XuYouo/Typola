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

#[test]
fn caret_reveals_only_the_emphasis_being_edited() {
    let lines = project("*你好*吗 **粗体**");
    let line = &lines[0];
    let active = |col| visible(&line.with_delimiters(&line.revealed_delimiters(0, Some((0, col)))));
    assert_eq!(active(0), "你好吗 粗体");
    assert_eq!(active(2), "*你好*吗 粗体");
    assert_eq!(active(4), "你好吗 粗体");
    assert_eq!(active(8), "你好吗 **粗体**");
    assert_eq!(active(line.len), "你好吗 粗体");

    let nested = project("***甲\n乙***");
    for (row, expected) in ["***甲", "乙***"].into_iter().enumerate() {
        let line = &nested[row];
        let markers = line.revealed_delimiters(row, Some((1, 0)));
        assert_eq!(visible(&line.with_delimiters(&markers)), expected);
    }
    let code = project(r"`*原样*` \*原样\*");
    assert!(code[0].emphasis.is_empty());
    assert_eq!(code[0].other_delimiters.len(), 2);
    assert_eq!(visible(&code[0]), "*原样* *原样*");
}

#[test]
fn display_fences_preserve_tex_across_markdown_and_blank_lines() {
    let text = "正文\r\n$$\r\na_b\r\n\r\n# text\r\n$$\r\n后文";
    let lines = project(text);
    let m = &lines[1].math[0];
    assert_eq!(m.tex.as_ref(), "a_b\r\n\r\n# text");
    assert!(m.display);
    assert_eq!(m.lines_after, 4);
    assert_eq!(lines[4].kind, LineKind::Text);
    assert_eq!(lines[5].math[0].source, 0..2);
    let raw: Vec<_> = text.split('\n').map(str::to_string).collect();
    let chunked: Vec<_> = chunk_ranges(&raw)
        .into_iter()
        .flat_map(|r| project_fragment(&raw[r.clone()].join("\n"), r.start == 0))
        .collect();
    assert_eq!(chunked, lines);
    let code = project("```md\n$$\n\n$$\n```");
    assert!(code
        .iter()
        .all(|l| l.math.is_empty() && !l.math_block_opener));
    let html = project("<pre>\n$$\n\n$$\n</pre>");
    assert!(html
        .iter()
        .all(|l| l.math.is_empty() && !l.math_block_opener));
    assert!(project("$$")[0].math_block_opener);
    let empty = project("$$\n\n$$");
    assert_eq!(empty[1].math[0].tex.as_ref(), "");
    assert!(project("价格 $5–$10")[0].math.is_empty());
}

#[test]
fn cjk_quoted_emphasis_is_lossless_and_scoped() {
    let raw = r#"阅读**《说明》**再看*“用法”*，代码 `**《保留》**` 与 $a*b$。"#;
    let lines = project(raw);
    let row = &lines[0];
    assert_eq!(
        visible(row),
        "阅读《说明》再看“用法”，代码 **《保留》** 与 $a*b$。"
    );
    assert!(
        row.glyphs
            .iter()
            .find(|g| g.text == "说")
            .unwrap()
            .style
            .bold
    );
    assert!(
        row.glyphs
            .iter()
            .find(|g| g.text == "用")
            .unwrap()
            .style
            .italic
    );
    for g in &row.glyphs {
        assert_eq!(raw.chars().nth(g.source.start), g.text.chars().next());
    }
    assert!(row
        .with_delimiters(&row.revealed_delimiters(0, Some((0, 5))))
        .glyphs
        .iter()
        .map(|g| g.text.as_str())
        .collect::<String>()
        .contains("**《说明》**"));
}

#[test]
fn highlights_nest_in_prose_and_remain_literal_in_code_and_math() {
    let rows = project(r#"==**重点**与 $x$== `==原样==` $a==b$ \==转义=="#);
    let row = &rows[0];
    assert_eq!(visible(row), "重点与 $x$ ==原样== $a==b$ ==转义==");
    assert!(row.glyphs[0].style.bold && row.glyphs[0].style.mark);
    assert!(row.math[0].style.mark);
    assert!(!row.math[1].style.mark);
    assert!(row
        .glyphs
        .iter()
        .filter(|g| g.style.code)
        .all(|g| !g.style.mark));
    let code = project("左 `` ` `` 右");
    let tick = code[0].glyphs.iter().find(|g| g.style.code).unwrap();
    assert_eq!(tick.source, 5..6);
    let active = code[0].with_delimiters(&code[0].revealed_delimiters(0, Some((0, 5))));
    assert_eq!(active.glyphs.iter().filter(|g| g.text == "`").count(), 5);
}
