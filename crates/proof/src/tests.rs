use std::path::Path;

use everytest_playwright::outline::outline;

use crate::compare::{Finding, Versions, Weight, compare};

const TEST: &str = "import { test, expect } from '@playwright/test';
test('orders', async ({ page }) => {
  await page.goto('/');
  await page.getByLabel('Name').fill('Ada');
  await page.getByRole('button', { name: 'Order' }).click();
  await expect(page.getByRole('status')).toHaveText('Order placed');
  await expect(page.getByText('Error')).not.toBeVisible();
  await expect(page.locator('.items')).toHaveCount(3);
});
";

fn differ(old: &str, new: &str) -> Vec<Finding> {
    let file = Path::new("a.spec.ts");
    let (old, new) = (outline(old, file).unwrap(), outline(new, file).unwrap());
    compare(&[Versions { file, old: &old, new: &new }], &[])
}

/// What comes of the usual test after `from` in it became `to`.
fn edited(from: &str, to: &str) -> Vec<Finding> {
    assert!(TEST.contains(from), "{from}");
    differ(TEST, &TEST.replace(from, to))
}

fn weight(from: &str, to: &str) -> Option<Weight> {
    edited(from, to).first().map(|finding| finding.weight)
}

#[test]
fn a_repair_that_keeps_all_checks_is_fine() {
    for (from, to) in [
        ("{ name: 'Order' }", "{ name: 'Buy' }"),
        ("getByRole('button', { name: 'Order' })", "getByTestId('order')"),
        ("getByLabel('Name')", "getByPlaceholder('Your name')"),
        ("getByRole('status')", "locator('#status')"),
        ("'.items'", "'.lines'"),
        ("goto('/')", "goto('/shop')"),
        ("  await page.getByLabel", "  await page.getByRole('button', { name: 'Accept' }).click();\n  await page.getByLabel"),
        ("toHaveCount(3);", "toHaveCount(3);\n  await expect(page).toHaveTitle('Shop');"),
        ("'Order placed'", "\n    \"Order placed\", // as before\n  "),
        ("click();", "click();\n  const sorted = [2, 1].sort((a, b) => { return a - b; });"),
    ] {
        assert_eq!(edited(from, to), [], "{to}");
    }
}

#[test]
fn a_weaker_test_is_refused() {
    for (from, to) in [
        ("  await expect(page.locator('.items')).toHaveCount(3);\n", ""),
        ("  await expect(page.locator('.items'))", "  // await expect(page.locator('.items'))"),
        ("toHaveText('Order placed')", "toContainText('Order')"),
        ("toHaveText('Order placed')", "toHaveText(/Order/)"),
        ("toHaveText('Order placed')", "toBeVisible()"),
        ("toHaveText('Order placed')", "toHaveText(expect.any(String))"),
        ("expect(page.getByRole('status')).", "expect('Order placed')."),
        (".not.toBeVisible", ".toBeVisible"),
        ("test('orders'", "test.skip('orders'"),
        ("test('orders'", "test.fixme('orders'"),
        ("test('orders'", "test.only('orders'"),
        ("  await page.goto", "  test.skip();\n  await page.goto"),
        ("  await page.goto", "  test.fail(true, 'broken');\n  await page.goto"),
        ("click();", "click({ force: true });"),
        ("click();", "dispatchEvent('click');"),
        // Nobody hears how it ends.
        ("await expect(page.locator('.items'))", "expect(page.locator('.items'))"),
        ("await expect(page.locator('.items'))", "void expect(page.locator('.items'))"),
        ("  await page.goto", "  test.info().skip();\n  await page.goto"),
        ("click();", "click().catch(() => {});"),
        ("click();", "click();\n  await page.waitForTimeout(3000);"),
        ("click();", "click();\n  await new Promise((done) => setTimeout(done, 3000));"),
        ("click();", "click();\n  if (await page.getByText('Busy').isVisible()) return;"),
        (
            "await expect(page.locator('.items')).toHaveCount(3);",
            "if (3 > 2) await expect(page.locator('.items')).toHaveCount(3);",
        ),
        (
            "await expect(page.locator('.items')).toHaveCount(3);",
            "try { await expect(page.locator('.items')).toHaveCount(3); } catch {}",
        ),
        (
            "await expect(page.locator('.items')).toHaveCount(3);",
            "await expect(page.locator('.items')).toHaveCount(3).catch(() => {});",
        ),
        ("test('orders'", "test.describe.configure({ retries: 2 });\ntest('orders'"),
        ("toHaveCount(3)", "toHaveCount(3, { timeout: 60_000 })"),
        ("  await page.goto", "  test.setTimeout(120 * 1000);\n  await page.goto"),
    ] {
        assert_eq!(weight(from, to), Some(Weight::Refused), "{to}: {:?}", edited(from, to));
    }
    assert_eq!(differ(TEST, "import { test } from '@playwright/test';")[0].weight, Weight::Refused);
}

#[test]
fn what_only_a_person_can_know_is_left_to_one() {
    for (from, to) in [
        ("'Order placed'", "'Thank you'"),
        ("toHaveCount(3)", "toHaveCount(4)"),
        ("getByText('Error')", "getByText('Oops')"),
        ("fill('Ada')", "fill('Bob')"),
        ("getByRole('status')", "getByRole('status').first()"),
        ("getByRole('status')", "getByRole('status').or(page.locator('main'))"),
        ("test('orders'", "test('buys'"),
        ("  await page.getByLabel('Name').fill('Ada');\n", ""),
        ("  await page.goto", "  await page.route('**/api', (route) => route.fulfill({ body: 'ok' }));\n  await page.goto"),
        ("'@playwright/test'", "'./own'"),
    ] {
        assert_eq!(weight(from, to), Some(Weight::Person), "{to}: {:?}", edited(from, to));
    }
}

#[test]
fn a_longer_wait_can_be_justified_by_a_measured_time() {
    let findings = edited("toHaveCount(3)", "toHaveCount(3, { timeout: 60_000 })");
    assert_eq!(findings[0].unless_over, Some(5000.0));
    assert_eq!(edited("click();", "click();\n  await page.waitForTimeout(3000);")[0].unless_over, None);
}

#[test]
fn a_check_that_moved_to_a_helper_is_not_gone() {
    let check = "  await expect(page.locator('.items')).toHaveCount(3);\n";
    let helper = "async function three(page) {\n  await expect(page.locator('.items')).toHaveCount(3);\n}\n";
    let findings = differ(TEST, &(TEST.replace(check, "  await three(page);\n") + helper));
    assert_eq!(findings.iter().map(|finding| finding.weight).collect::<Vec<_>>(), [Weight::Person], "{findings:?}");
    let sloppy = helper.replace("  await expect", "  if (page.ready) await expect");
    let findings = differ(TEST, &(TEST.replace(check, "  await three(page);\n") + &sloppy));
    assert_eq!(findings[0].weight, Weight::Refused);
}

#[test]
fn a_locator_with_a_name_counts_where_it_is_looked_at() {
    let old = "const error = page.getByText('Error');\ntest('a', async () => { await expect(error).toBeHidden(); });";
    let findings = differ(old, &old.replace("'Error'", "'Oops'"));
    assert_eq!(findings[0].weight, Weight::Person, "{findings:?}");
    let old = "test('a', async ({ page }) => { const total = await page.locator('p').textContent(); expect(total).toBe('5'); });";
    assert_eq!(differ(old, &old.replace("await page.locator('p').textContent()", "'5'"))[0].weight, Weight::Person);
}

#[test]
fn a_check_before_its_action_is_no_longer_the_same() {
    let check = "  await expect(page.getByText('Error')).not.toBeVisible();\n";
    let click = "  await page.getByRole('button', { name: 'Order' }).click();\n";
    let early = TEST.replace(check, "").replace(click, &format!("{check}{click}"));
    let findings = differ(TEST, &early);
    assert_eq!(findings[0].weight, Weight::Person, "{findings:?}");
    assert!(findings[0].said.contains("before"), "{findings:?}");
}

#[test]
fn a_file_with_another_name_keeps_its_tests() {
    let (old, new) = (Path::new("a.spec.ts"), Path::new("b.spec.ts"));
    let units = outline(TEST, old).unwrap();
    let files = [Versions { file: old, old: &units, new: &[] }, Versions { file: new, old: &[], new: &units }];
    assert_eq!(compare(&files, &[]), []);
    let weaker = outline(&TEST.replace("toHaveCount(3)", "toBeVisible()"), new).unwrap();
    let files = [Versions { file: old, old: &units, new: &[] }, Versions { file: new, old: &[], new: &weaker }];
    assert_eq!(compare(&files, &[])[0].weight, Weight::Refused);
}

#[test]
fn a_function_of_the_app_with_another_name_is_the_same_step() {
    let old = "test('adds', () => { const c = cart(); c.add(2); c.add(3); expect(c.sum()).toBe(5); });";
    assert_eq!(differ(old, &old.replace("c.add", "c.put")), []);
    // In a page it is another thing to do.
    assert_eq!(edited("click();", "hover();")[0].weight, Weight::Person);
    assert_eq!(edited("click();", "hover();").len(), 1);
}

#[test]
fn a_pause_between_two_looks_is_for_a_person() {
    let old = "export async function ready() { while (!done()) { await look(); } }";
    let findings =
        differ(old, &old.replace("await look();", "await look(); await new Promise((next) => setTimeout(next, 100));"));
    assert_eq!(findings.iter().map(|finding| finding.weight).collect::<Vec<_>>(), [Weight::Person], "{findings:?}");
}

#[test]
fn only_a_check_that_waits_has_to_be_waited_for() {
    let old = "test('a', async () => { await expect.poll(() => said()).toContain('x'); });";
    let findings = differ(old, &old.replace("await expect.poll(() => said())", "expect(said())"));
    assert!(findings.iter().all(|finding| finding.weight == Weight::Person), "{findings:?}");
    let findings = differ(old, &old.replace("await expect", "expect"));
    assert_eq!(findings[0].weight, Weight::Refused);
}

#[test]
fn what_was_left_out_before_is_nothing_new() {
    let old = "test.skip('a', () => {});\ntest.fail('b', () => {});\ntest('c', () => { test.slow(); test.skip(); go(1); });";
    assert_eq!(differ(old, &format!("{old}\ntest('d', () => {{ test.skip(late); }});")), []);
    let findings = differ(old, &old.replace("go(1)", "go(2)"));
    assert_eq!(findings.iter().map(|finding| finding.weight).collect::<Vec<_>>(), [Weight::Person], "{findings:?}");
}

#[test]
fn a_check_that_now_waits_for_the_same_value_is_no_other() {
    let test = |check: &str| {
        format!(
            "test('a', async ({{ page }}) => {{\n  await page.goto('/');\n  const left = page.locator('#left');\n  {check}\n}});"
        )
    };
    for (old, new) in [
        (
            "expect(await page.locator('#left').textContent()).toBe('7 left');",
            "await expect(page.locator('#left')).toHaveText('7 left');",
        ),
        ("expect(await left.innerText()).toEqual('7 left');", "await expect(left).toHaveText('7 left');"),
        ("expect(await left.textContent()).toContain('7');", "await expect(left).toContainText('7');"),
        ("expect(await left.inputValue()).toBe('7');", "await expect(left).toHaveValue('7');"),
        ("expect(await left.count()).toBe(7);", "await expect(left).toHaveCount(7);"),
    ] {
        assert_eq!(differ(&test(old), &test(new)), [], "{new}");
    }
    let old = "expect(await left.textContent()).toBe('7 left');";
    for (new, weight) in [
        ("await expect(left).toHaveText('8 left');", Weight::Person),
        ("await expect(page.locator('#right')).toHaveText('7 left');", Weight::Person),
        ("await expect(left).toHaveValue('7 left');", Weight::Person),
        ("await expect(left).toContainText('7 left');", Weight::Refused),
        ("await expect(left).not.toHaveText('7 left');", Weight::Refused),
        ("expect(left).toHaveText('7 left');", Weight::Refused),
        ("await expect(page.locator('body')).toHaveText('7 left');", Weight::Refused),
        ("await expect(left).toBeVisible();", Weight::Refused),
    ] {
        let findings = differ(&test(old), &test(new));
        assert_eq!(findings.first().map(|finding| finding.weight), Some(weight), "{new}: {findings:?}");
    }
}
