use std::path::Path;

use everytest_language::{ExprKind, StmtKind};

use crate::{Translation, translate};

fn typescript(source: &str) -> Translation {
    translate(source, Path::new("a.spec.ts")).unwrap()
}

fn obstacles(source: &str) -> Vec<String> {
    typescript(source).obstacles.into_iter().map(|obstacle| format!("{}: {}", obstacle.at.line, obstacle.what)).collect()
}

#[test]
fn positions_do_not_matter_and_types_are_gone() {
    let typed = typescript("const a: number = (1 as number)!;\ntype B = string;\nfunction f(x?: B): void { return g<B>(x); }");
    let plain = typescript("const a = 1; function f(x) { return g(x) }");
    assert!(typed.obstacles.is_empty());
    assert_eq!(typed.module, plain.module);
}

#[test]
fn an_import_used_as_a_type_only_is_none() {
    let translation = typescript("import { test, Page } from 'x'; import type { A } from 'y'; test('a', (page: Page) => {});");
    assert_eq!(translation.module.imports.iter().map(|import| &*import.local).collect::<Vec<_>>(), ["test"]);
}

#[test]
fn a_wait_overlaps_unless_it_is_awaited() {
    let translation = typescript("const a = page.waitForEvent('x'); await page.waitForEvent('y'); page.click();");
    let kinds: Vec<_> = translation
        .module
        .body
        .iter()
        .map(|statement| match &statement.kind {
            StmtKind::Let { value: Some(value), .. } | StmtKind::Expr(value) => &value.kind,
            other => panic!("{other:?}"),
        })
        .collect();
    assert!(matches!(kinds[..], [ExprKind::Start(_), ExprKind::Wait(_), ExprKind::Call { .. }]), "{kinds:?}");
}

#[test]
fn says_what_it_cannot_translate_and_where() {
    assert_eq!(obstacles("let a = 1;\nfunction* b() {}\nouter: while (a) {}"), ["2: a generator function", "3: a label"]);
}

#[test]
fn knows_what_a_file_needs_from_outside() {
    let translation = typescript("import x from 'y'; const a = 1; process.exit(a + x); function f() { return b; }");
    assert_eq!(translation.globals.iter().map(|(name, _)| &**name).collect::<Vec<_>>(), ["process", "b"]);
    assert_eq!(translation.methods.iter().map(|(name, at)| (&**name, at.column)).collect::<Vec<_>>(), [("exit", 41)]);
}

#[test]
fn reports_broken_files() {
    let error = translate("const a = ;", Path::new("a.ts")).unwrap_err();
    assert_eq!((error.at.line, error.at.column), (1, 11));
}

#[test]
fn functions_for_the_page_become_javascript() {
    let source = "page.evaluate((a?: number, [b]: string[] = []) => (window as any).x!.y<B>(a as unknown) satisfies C, 1);";
    let translation = typescript(source);
    assert!(translation.obstacles.is_empty(), "{:?}", translation.obstacles);
    let StmtKind::Expr(call) = &translation.module.body[0].kind else { panic!() };
    let ExprKind::Call { arguments, .. } = &call.kind else { panic!() };
    let everytest_language::Item::One(function) = &arguments[0] else { panic!() };
    let ExprKind::InPage(source) = &function.kind else { panic!() };
    assert_eq!(source.replace(' ', ""), "(a,[b]=[])=>(window).x.y(a)");
}
