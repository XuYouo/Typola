use zmark_core::{
    document::{Document, DocumentStatus},
    outliner::{self, Node, Outline},
};

#[test]
fn pair_roundtrip_preserves_identity_mirrors_notes_and_metadata_only_edits() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("研究.md");
    let mut outline = Outline::import_markdown("- 中文🙂\n  - [ ] 子节点\n    > 备注\n- Second");
    let id = outline.nodes[0].id.clone();
    outline.mirror_after(2, &id).unwrap();
    let mut doc = Document::new_scratch();
    doc.set_outline(outline.clone());
    doc.save_to(path.clone()).unwrap();
    assert_eq!(
        Document::from_file(path.clone()).unwrap().outline,
        Some(outline.clone())
    );
    outline.nodes[0].collapsed = true;
    doc.set_outline(outline.clone());
    assert_eq!(doc.status, DocumentStatus::Modified);
    doc.save().unwrap();
    assert_eq!(Document::from_file(path).unwrap().outline, Some(outline));
}
#[test]
fn interrupted_body_write_can_read_previous_revision() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.md");
    let old = Outline::import_markdown("- before");
    let mut doc = Document::new_scratch();
    doc.set_outline(old.clone());
    doc.save_to(path.clone()).unwrap();
    let raw = std::fs::read_to_string(outliner::sidecar_path(&path)).unwrap();
    let mut next = old.clone();
    next.nodes[0].text = "after".into();
    outliner::prepare_save(&path, &next, Some(&old), Some(&raw), false).unwrap();
    assert_eq!(Document::from_file(path).unwrap().outline, Some(old));
}
#[test]
fn changed_sidecar_is_never_overwritten() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("notes.md");
    let mut doc = Document::new_scratch();
    doc.set_outline(Outline::new());
    doc.save_to(path.clone()).unwrap();
    let mut local = doc.outline.clone().unwrap();
    local.nodes[0].text = "local".into();
    doc.set_outline(local);
    std::fs::write(outliner::sidecar_path(&path), "external").unwrap();
    assert!(doc.save().is_err());
    assert_eq!(
        std::fs::read_to_string(outliner::sidecar_path(&path)).unwrap(),
        "external"
    );
}
#[test]
fn subtree_outdent_preserves_remaining_siblings() {
    let mut o = Outline::import_markdown("- root\n  - a\n    - child\n  - b\n- end");
    let id = o.nodes[1].id.clone();
    o.indent(1, true);
    o.validate().unwrap();
    assert_eq!(
        o.nodes
            .iter()
            .map(|n| (n.depth, n.text.as_str()))
            .collect::<Vec<_>>(),
        vec![(0, "root"), (1, "b"), (0, "a"), (1, "child"), (0, "end")]
    );
    assert_eq!(o.nodes[2].id, id);
}
#[test]
fn delete_source_materializes_surviving_mirrors() {
    let mut o = Outline::import_markdown("- source\n- tail");
    let source = o.nodes[0].id.clone();
    let mirror = o.mirror_after(1, &source).unwrap();
    o.delete(0);
    o.validate().unwrap();
    let n = &o.nodes[o.index(&mirror).unwrap()];
    assert_eq!(n.text, "source");
    assert_eq!(n.mirror, None);
}
#[test]
fn opml_roundtrip_rekeys_and_preserves_graph() {
    let mut o = Outline::import_markdown("- A & 中文\n  - B\n- C");
    o.nodes[1].note = "line 1\nline 2".into();
    let id = o.nodes[0].id.clone();
    o.nodes[2].text = format!("[[{id}|A]]");
    o.mirror_after(2, &id).unwrap();
    let new = Outline::import_opml(&o.opml()).unwrap();
    new.validate().unwrap();
    assert_ne!(new.nodes[0].id, id);
    assert_eq!(new.nodes[1].note, o.nodes[1].note);
    assert_eq!(new.nodes[3].mirror, Some(new.nodes[0].id.clone()));
    assert_eq!(new.backlinks(&new.nodes[0].id), vec![2]);
}
#[test]
fn invalid_hierarchies_and_mirror_cycles_are_rejected() {
    let mut o = Outline {
        nodes: vec![Node::new(0, "a"), Node::new(2, "b")],
    };
    assert!(o.validate().is_err());
    o.nodes[1].depth = 0;
    o.nodes[0].mirror = Some(o.nodes[1].id.clone());
    o.nodes[1].mirror = Some(o.nodes[0].id.clone());
    assert!(o.validate().is_err());
}

#[test]
fn collapse_respects_focused_root_and_preserves_every_node_text() {
    let mut outline =
        Outline::import_markdown("- 父节点\n  - 子节点\n    - 孙节点🙂\n  - 第二个子节点\n- 末尾");
    let before = outline
        .nodes
        .iter()
        .map(|n| (n.id.clone(), n.text.clone()))
        .collect::<Vec<_>>();
    let root = outline.nodes[0].id.clone();
    assert_eq!(outline.visible_indices(Some(&root)), vec![0, 1, 2, 3]);
    outline.nodes[0].collapsed = true;
    assert_eq!(outline.visible_indices(Some(&root)), vec![0]);
    assert_eq!(outline.visible_indices(None), vec![0, 4]);
    outline.nodes[0].collapsed = false;
    assert_eq!(outline.visible_indices(Some(&root)), vec![0, 1, 2, 3]);
    assert_eq!(
        outline
            .nodes
            .iter()
            .map(|n| (n.id.clone(), n.text.clone()))
            .collect::<Vec<_>>(),
        before
    );
}

#[test]
fn reopening_ancestor_keeps_nested_fold_state_and_siblings() {
    let mut outline = Outline::import_markdown("- A\n  - B\n    - C\n  - D\n- E");
    outline.nodes[1].collapsed = true;
    assert_eq!(outline.visible_indices(None), vec![0, 1, 3, 4]);
    outline.nodes[0].collapsed = true;
    assert_eq!(outline.visible_indices(None), vec![0, 4]);
    outline.nodes[0].collapsed = false;
    assert_eq!(outline.visible_indices(None), vec![0, 1, 3, 4]);
    let nested = outline.nodes[1].id.clone();
    assert_eq!(outline.visible_indices(Some(&nested)), vec![1]);
    outline.nodes[1].collapsed = false;
    assert_eq!(outline.visible_indices(Some(&nested)), vec![1, 2]);
}
