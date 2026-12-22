"""Run with TMPDIR=/tmp uv run --no-project --with playwright python design/gpui-redesign/test_preview.py."""

from pathlib import Path
from shutil import which

from playwright.sync_api import expect, sync_playwright

PREVIEW = Path(__file__).with_name("orbist.html").resolve().as_uri()
TASK = '#orbit-crew [data-task="ORB-26"]'


def start(browser, errors):
    page = browser.new_page()
    page.on("pageerror", lambda error: errors.append(str(error)))
    page.set_default_timeout(3000)
    page.goto(PREVIEW)
    page.keyboard.press("Escape")
    expect(page.locator("#overlay")).to_be_hidden()
    return page


def settings_navigation(page):
    page.click("#open-settings")
    expect(page.locator("#settings-pages > button")).to_have_text([
        "Accounts", "Routing", "Token optimization", "Usage & costs", "Limits & safeguards",
        "General", "Appearance", "Keyboard", "Panels", "Projects", "Skills", "Automation",
        "Devices", "Integrations", "Secrets", "Observe",
    ])
    page.click('[data-settings-page="runbooks"]')
    copy = page.get_by_role("button", name="Make your own").first
    copy.click()
    expect(page.locator("#skill-status")).to_have_text("Copied as My Rigor levels")
    copy.click()
    expect(page.locator("#skill-status")).to_contain_text("already exists")
    page.fill("#skill-body", "Read {{input}}")
    page.click("#skill-preview")
    expect(page.locator("#skill-status")).to_contain_text("Retry preview")
    page.fill("#skill-sample", "notes")
    page.click("#skill-preview")
    expect(page.locator("#skill-status")).to_have_text("Read notes · No side effects ran")
    for key, title in (("routing", "Routing"), ("models", "Token optimization"), ("limits", "Limits & safeguards")):
        page.click(f'[data-settings-page="{key}"]')
        expect(page.locator("#settings-title")).to_have_text(title)


def limits_and_routing(page):
    page.click("#open-settings")
    page.click('[data-settings-page="limits"]')
    expect(page.locator("#budget-value")).to_have_text("Not configured")
    page.click("#budget-value")
    page.fill("#budget-input", "5")
    page.click("#budget-save")
    expect(page.locator("#budget-status")).to_contain_text("Budget reached")
    page.click("#budget-value")
    page.click("#budget-clear")
    expect(page.locator("#budget-value")).to_have_text("Not configured")
    page.click('[data-settings-page="routing"]')
    page.click("#simulate-route")
    expect(page.locator("#sim-result")).to_contain_text("No eligible route")
    page.select_option("#sim-model", "Claude")
    page.click("#simulate-route")
    expect(page.locator("#sim-result")).to_contain_text("Claude → Personal")
    page.click("#sim-up")
    page.select_option("#sim-model", "Unassigned")
    page.select_option("#sim-fallback", "Codex")
    page.click("#simulate-route")
    expect(page.locator("#sim-result")).to_contain_text("Codex → Work")


def narrow_navigation_real_fonts(page):
    page.set_viewport_size({"width": 640, "height": 480})
    page.click("#open-settings")
    page.evaluate("document.fonts.ready")
    assert page.evaluate("document.fonts.check(\'14px \"Space Grotesk\"\')")
    page.evaluate('document.body.style.zoom = "1.5"')
    expect(page.locator("#settings-pages > p.eyebrow").first).to_be_visible()
    overflow = page.evaluate("""() => [...document.querySelectorAll('#settings-pages button')]
        .filter(element => element.getBoundingClientRect().right > innerWidth + 1 || element.scrollWidth > element.clientWidth + 1)
        .map(element => element.textContent.trim())""")
    assert not overflow, overflow


def settings_search(page):
    page.click("#open-settings")
    page.fill("#settings-search", "models")
    expect(page.locator('[data-settings-page="models"]')).to_be_visible()
    expect(page.locator('[data-settings-page="routing"]')).to_be_visible()
    expect(page.locator('[data-settings-page="panels"]')).to_be_hidden()
    page.click('[data-settings-page="models"]')
    expect(page.locator("#settings-search")).to_have_value("models")
    page.fill("#settings-search", "not-a-setting")
    expect(page.locator("#settings-search-empty")).to_be_visible()


def keyboard_search(page):
    page.click("#open-settings")
    page.click('[data-settings-page="keyboard"]')
    page.click("#key-test")
    page.press("#key-test", "Control+b")
    expect(page.locator("#key-test-result")).to_have_text("Would run: Task board")
    page.fill("#key-filter", "task board")
    expect(page.get_by_text("Task board", exact=True)).to_be_visible()
    expect(page.get_by_text("Open cards", exact=True)).to_be_hidden()
    page.click('[data-record="Task board"]')
    page.press('[data-record="Task board"]', "Alt+m")
    expect(page.locator("#key-test-result")).to_have_text("Reserved for Talk")
    page.click('[data-record="Task board"]')
    page.press('[data-record="Task board"]', "Control+k")
    page.click("#key-test-result button")
    expect(page.locator('[data-record="Task board"]').locator("..")).to_contain_text("Ctrl+K")
    page.fill("#key-filter", "no such shortcut")
    expect(page.locator("#key-empty")).to_be_visible()
    page.click('[data-settings-page="panels"]')
    page.click("#visible-0")
    expect(page.locator("#layout-preview")).not_to_contain_text("Activity")
    page.click("#layout-reset")
    expect(page.locator("#layout-preview")).to_contain_text("Activity")


def appearance_preview(page):
    page.click("#open-settings")
    page.click('[data-settings-page="appearance"]')
    expect(page.locator("#settings-page")).to_contain_text("Review is ready")
    expect(page.locator("#settings-page")).to_contain_text("ORB-123")
    page.select_option("#preview-theme", label="Light")
    assert page.locator("html").get_attribute("data-light") == "true"
    page.click("#undo-appearance")
    assert page.locator("html").get_attribute("data-light") == "false"
    page.select_option("#preview-theme", label="Light")
    page.reload()
    assert page.locator("html").get_attribute("data-light") == "true"


def automation_preview(page):
    page.click("#open-settings")
    page.click('[data-settings-page="automation"]')
    page.click("#automation-preview")
    expect(page.locator("#automation-preview-result")).to_contain_text("2025-01-03 08:30 UTC")
    expect(page.locator("#automation-preview-result")).to_contain_text("No work will run")


def connection_recovery(page):
    page.click("#open-settings")
    page.click('[data-settings-page="integrations"]')
    page.click("#mcp-check")
    expect(page.locator("#mcp-status")).to_contain_text("Executable missing")
    page.click("#mcp-reconnect")
    expect(page.locator("#mcp-status")).to_contain_text("authenticate again")
    page.click('[data-settings-page="secrets"]')
    expect(page.get_by_text("Expiry unknown", exact=False).first).to_be_visible()
    page.click("#secret-replace")
    expect(page.locator("#secret-rotation")).to_contain_text("Affected use: sample task")
    expect(page.locator("#secret-rotation input")).to_have_count(0)
    page.click("#rotation-cancel")
    expect(page.locator("#secret-rotation")).to_be_hidden()
    page.click("#secret-replace")
    page.click("#rotation-confirm")
    expect(page.locator("#secret-status")).to_contain_text("Credential replaced")


def secret_confirmation(page):
    page.click("#open-settings")
    page.click('[data-settings-page="secrets"]')
    page.click("#secret-end")
    expect(page.locator("#secret-confirm")).to_contain_text("Affected use: sample task")
    page.click("#secret-cancel")
    expect(page.locator("#secret-confirm")).to_be_hidden()
    page.click("#secret-end")
    page.click("#secret-confirm-end")
    expect(page.locator("#secret-status")).to_contain_text("Access ended")


def account_actions(page):
    page.click("#open-settings")
    page.click('[data-settings-page="intelligence"]')
    page.click("#account-menu")
    page.click("#account-refresh")
    expect(page.locator("#account-status")).to_contain_text("Refreshed Claude")
    page.get_by_text("Inspect models", exact=True).click()
    expect(page.locator("#account-edit")).to_contain_text("claude-sonnet-5-5")
    page.click("#account-reconnect")
    expect(page.locator("#login-review")).to_be_visible()
    page.click("#login-cancel")
    expect(page.locator("#login-key")).to_have_value("")


def usage_filters(page):
    page.click("#open-settings")
    page.click('[data-settings-page="usage"]')
    results = page.locator("#usage-results")
    expect(results).to_contain_text("494000 tokens")
    account = page.locator('[data-filter="account"]')
    account.select_option("Studio")
    expect(results).to_contain_text("100000 tokens")
    expect(results).not_to_contain_text("home-server")
    expect(results).not_to_contain_text("claude-sonnet")
    results.get_by_role("button", name="Review tests").click()
    expect(results).to_contain_text("Contributing task")
    page.click("#usage-back")
    expect(account).to_have_value("Studio")
    expect(results).to_contain_text("100000 tokens")


def unavailable_remote_pages(page):
    page.click("#open-settings")
    page.click('[data-settings-page="intelligence"]')
    page.select_option("#device-target", "1")
    for key in ("models", "usage", "limits"):
        page.click(f'[data-settings-page="{key}"]')
        expect(page.locator("#settings-page")).to_contain_text("This page is unavailable on studio-mac")
    page.get_by_role("button", name="Choose this computer").click()
    expect(page.locator("#settings-title")).to_have_text("Limits & safeguards")
    expect(page.locator("#settings-page")).to_contain_text("Usage reporting")


def device_scope(page):
    page.click("#open-settings")
    page.click('[data-settings-page="intelligence"]')
    assert page.evaluate('document.querySelector("#settings-eyebrow").compareDocumentPosition(document.querySelector("#device-banner")) & Node.DOCUMENT_POSITION_FOLLOWING')
    page.select_option("#device-target", "2")
    for key in ("routing", "projects", "integrations", "secrets", "observe"):
        page.click(f'[data-settings-page="{key}"]')
        expect(page.locator("#device-banner")).to_contain_text("Editing Laptop")
        page.locator("#device-banner button").last.click()
        expect(page.locator("#device-banner")).to_contain_text("Pending rev")
    page.click('[data-settings-page="panels"]')
    expect(page.locator("#device-picker")).to_be_hidden()
    page.click('[data-settings-page="projects"]')
    page.select_option("#device-target", "0")
    expect(page.locator("#device-banner")).not_to_contain_text("Pending rev")


def settings(page):
    page.click("#open-settings")
    page.click('[data-settings-page="models"]')


def updates(page):
    for scenario, message in (("failed", "verification failed"), ("rollback", "Rolled back"), ("success", "ready to restart")):
        page.goto(f"{PREVIEW}?update={scenario}")
        page.keyboard.press("Escape")
        page.click("#open-settings")
        page.click('[data-settings-page="general"]')
        page.press("#check-updates", "Enter")
        expect(page.locator("#update-action")).to_be_focused()
        page.keyboard.press("Enter")
        expect(page.locator("#update-status")).to_contain_text(message)
        if scenario == "success":
            page.keyboard.press("Enter")
            expect(page.locator("#update-notes")).to_contain_text("What’s changed")
            expect(page.locator("#update-notes a")).to_have_attribute("href", "https://orbister.github.io/orbist/docs/whats-new/")
        expect(page.locator("#update-later")).to_be_focused()
        page.keyboard.press("Enter")
        expect(page.locator("#update-banner")).to_be_hidden()
        if scenario == "success":
            expect(page.get_by_text("Update history", exact=True)).to_be_visible()


def composer_placement(page):
    expect(page.locator("#composer")).to_have_attribute("placeholder", "Ask your first mate…")
    expect(page.locator("#composer")).to_have_css("text-overflow", "ellipsis")
    bar = page.locator("#composer-placement")
    advice = bar.locator("#placement-advice").bounding_box()
    choices = bar.locator("#placement-choices")
    group = choices.bounding_box()
    assert advice["y"] + advice["height"] <= group["y"]
    assert abs(advice["x"] + advice["width"] / 2 - group["x"] - group["width"] / 2) < 1
    right = group["x"]
    for label in ("Device", "Cloud · Claude", "Cloud · Codex"):
        button = choices.get_by_role("button", name=label, exact=True)
        expect(button).to_be_visible()
        expect(button).to_have_text(label)
        box = button.bounding_box()
        assert box["y"] == group["y"] and box["x"] == right
        right = box["x"] + box["width"] + 10
    expect(bar.get_by_role("button", name="Device", exact=True)).to_have_attribute("aria-pressed", "true")
    expect(page.locator("#placement-sandbox")).to_be_hidden()
    bar.get_by_role("button", name="Cloud · Codex", exact=True).click()
    expect(bar.get_by_role("button", name="Cloud · Codex", exact=True)).to_have_attribute("aria-pressed", "true")
    expect(page.locator("#placement-sandbox")).to_be_visible()
    expect(page.locator("#placement-sandbox > div")).to_have_text([
        "Codex cloud · device verification",
        "provider sandbox · no Orbist hooks",
        "Uses configured GitHub checkout",
    ])
    bar.get_by_role("button", name="Device", exact=True).click()
    expect(page.locator("#placement-sandbox")).to_be_hidden()


def keyboard(page):
    page.fill("#composer", "Recall a sent task")
    page.press("#composer", "Enter")
    page.fill("#composer", "Draft")
    page.press("#composer", "ArrowUp")
    expect(page.locator("#composer")).to_have_value("Recall a sent task")
    page.press("#composer", "ArrowDown")
    expect(page.locator("#composer")).to_have_value("Draft")
    page.click("#open-settings")
    page.click('[data-settings-page="keyboard"]')
    expect(page.get_by_text("Reset zoom", exact=True)).to_be_visible()
    expect(page.get_by_text("Showing cards over other apps is unavailable.", exact=False)).to_be_visible()


def legacy(page):
    page.evaluate("""() => {
        const key = 'orbist-design-reference-v1';
        const state = JSON.parse(localStorage.getItem(key));
        delete state.system1.enabled;
        delete state.runs;
        delete state.learning;
        state.system1.chain = 'gemini';
        state.power = {build: {wake: true, sleep: true}};
        localStorage.setItem(key, JSON.stringify(state));
    }""")
    page.reload()
    settings(page)
    expect(page.locator("#s1-chain")).to_have_value("gemini")
    expect(page.locator("#s1-enabled")).not_to_be_checked()
    expect(page.locator("#learning")).not_to_be_checked()
    page.click("#back-stage")
    page.click("#open-devices")
    page.click('#device-detail [data-action="health"]')
    expect(page.locator("#smart-wake, #smart-sleep")).to_have_count(0)


def managed_limits(page):
    page.click("#open-devices")
    page.click("#cloud-title")
    page.select_option("#primary", "Orbist Managed")
    expect(page.locator("#overlay")).to_contain_text("Sign-in alone grants no device access.")
    expect(page.locator("#overlay")).to_contain_text("Skip and work locally")
    page.click("#github")
    page.click("#apply-cloud")
    rows = page.locator("#cloud-rows")
    for limit in ("Workspaces · 1 / 3", "Computers ·", "Phones · 1 / 2",
                  "Storage in bytes · 24000000 / 100000000", "Monthly webhooks · 180 / 1000"):
        expect(rows).to_contain_text(limit)
    expect(rows).to_contain_text("GitHub · Mira")
    page.click("#signout")
    expect(rows).not_to_contain_text("GitHub · Mira")
    expect(page.locator("#signin")).to_be_visible()


def configuration(page):
    page.evaluate("localStorage.clear()")
    page.reload()
    expect(page.locator("#overlay")).to_contain_text("secrets or private instructions")
    page.context.grant_permissions(["clipboard-read", "clipboard-write"])
    page.click("#preview-git")
    assert page.evaluate("navigator.clipboard.readText()") == (
        "orbist --headless config migrate --source CHECKOUT_PATH --repo NEW_FOLDER --json"
    )
    page.click("#preview-local")
    assert page.evaluate("navigator.clipboard.readText()") == (
        "orbist --headless config migrate --source HOME_PATH --repo NEW_FOLDER --local --json"
    )
    page.keyboard.press("Escape")
    page.click("#open-devices")
    page.click('#device-detail [data-action="health"]')
    expect(page.locator("#home-configuration")).to_have_count(0)
    page.keyboard.press("Escape")
    page.click('#device-list [data-device="studio"]')
    page.click('#device-detail [data-action="health"]')
    card = page.locator("#home-configuration")
    expect(card).to_contain_text("Drift detected")
    expect(card).to_contain_text("settings.model")
    expect(card).to_contain_text(".orbist/config.toml:project.orbist")
    page.click('[data-action="home-repair"]')
    expect(card).to_contain_text("Drift detected")
    page.click('[data-action="home-cancel"]')
    expect(card).to_contain_text("Drift detected")
    page.click('[data-action="home-repair"]')
    page.click('[data-action="home-confirm"]')
    expect(card).to_contain_text("Up to date")
    expect(card).to_contain_text("Desired 18 · Applied 18")
    page.click('[data-action="home-rollback"]')
    expect(card).to_contain_text("Desired 18 · Applied 18")
    page.click('[data-action="home-confirm"]')
    expect(card).to_contain_text("Desired 18 · Applied 17")
    expect(card).to_contain_text("Update pending")
    card.get_by_role("button", name="Apply").click()
    expect(card).to_contain_text("Desired 18 · Applied 17")
    card.get_by_role("button", name="Confirm").click()
    expect(card).to_contain_text("Up to date")


def preferences(page):
    settings(page)
    expect(page.locator("#learning")).not_to_be_checked()
    expect(page.locator("#s1-enabled")).not_to_be_checked()
    page.check("#s1-enabled")
    expect(page.locator("#s1-status")).to_contain_text("token required")
    expect(page.locator("#s1-chain")).to_be_disabled()
    expect(page.locator("#s1-key")).to_be_enabled()
    page.click("#s1-save")
    expect(page.locator("#s1-chain")).to_be_enabled()
    page.check("#learning")
    page.click("#back-stage")
    page.click("#stage-action")
    expect(page.locator("#living-spec")).to_be_checked()
    page.uncheck("#living-spec")
    page.select_option("#placement", "build")
    expect(page.locator("#placement-note")).to_contain_text("Held")
    page.reload()
    page.click("#stage-action")
    expect(page.locator("#living-spec")).not_to_be_checked()
    expect(page.locator("#placement")).to_have_value("build")
    page.keyboard.press("Escape")
    page.click("#tab-fieldnotes")
    page.click("#stage-action")
    expect(page.locator("#living-spec")).to_be_checked()
    expect(page.locator("#placement option")).to_have_count(2)
    page.keyboard.press("Escape")
    page.click('#orbit-crew [data-task="FLD-12"]')
    expect(page.locator("#preview-move")).to_have_count(0)
    page.keyboard.press("Escape")
    settings(page)
    expect(page.locator("#learning")).to_be_checked()
    expect(page.locator("#s1-status")).to_contain_text("token required")


def move(page):
    page.click(TASK)
    page.click("#preview-move")
    expect(page.locator("#move-review")).to_contain_text("Source unchanged")
    page.click("#next-event")
    page.click("#preview-move")
    page.click("#confirm-move")
    page.reload()
    page.click(TASK)
    expect(page.locator("#run")).to_contain_text("Awaiting checkpoint verification")
    expect(page.locator("#run")).to_contain_text("Attempt 1")
    page.click("#next-event")
    expect(page.locator("#run")).to_contain_text("Attempt 2")
    expect(page.locator("#overlay")).to_contain_text("Resumed on Studio")
    page.click("#next-event")
    expect(page.locator("#run")).to_contain_text("Result confirmed")


def stop(page):
    page.click("#open-devices")
    page.select_option("#route", "Disconnected")
    page.click("#back-stage")
    page.click(TASK)
    page.click("#stop-tree")
    page.reload()
    page.click(TASK)
    expect(page.locator("#overlay")).to_contain_text("Stop requested")
    expect(page.locator("#next-event")).to_be_disabled()
    page.keyboard.press("Escape")
    page.click("#open-devices")
    page.select_option("#route", "Encrypted relay")
    page.select_option("#route", "Direct LAN")
    page.click("#back-stage")
    page.click(TASK)
    page.click("#next-event")
    expect(page.locator("#run")).to_contain_text("Subtask stopped")


def devices(page):
    page.click("#stage-action")
    page.select_option("#placement", "laptop")
    page.keyboard.press("Escape")
    page.click("#open-devices")
    page.click("#retirement")
    page.click("#retire")
    expect(page.locator("#retire")).to_be_disabled()
    page.keyboard.press("Escape")
    page.click('#device-list [data-device="laptop"]')
    page.click("#wake-laptop")
    page.click("#retirement")
    page.click("#retire")
    page.click("#retire")
    expect(page.locator('#device-list [data-device="laptop"]')).to_have_count(0)
    page.reload()
    page.click("#stage-action")
    expect(page.locator("#placement")).to_have_value("laptop")
    expect(page.locator("#placement-note")).to_contain_text("Retired")
    page.keyboard.press("Escape")


def approval(page):
    page.clock.install()
    page.click("#open-devices")
    page.click("#add-computer")
    page.check('input[name="worker-key"][value="one"]')
    page.clock.fast_forward(301000)
    page.click("#pair")
    expect(page.locator("#grant")).to_contain_text("expired")
    expect(page.locator("#pair")).to_be_disabled()
    page.keyboard.press("Escape")
    page.click("#add-computer")
    page.click("#deny-host")
    expect(page.locator("#machine-session")).to_be_hidden()
    page.click("#add-computer")
    page.click("#pair")
    expect(page.locator("#grant")).to_contain_text("Confirm the fingerprint")
    page.check('input[name="worker-key"][value="two"]')
    page.click("#pair")
    expect(page.locator("#overlay-title")).to_contain_text("Machine setup")
    page.clock.run_for(5000)
    page.keyboard.press("Escape")
    expect(page.locator('#device-list [data-device="cedar"]')).to_be_visible()
    page.click("#back-stage")
    page.click(TASK)
    page.click("#next-event")
    page.select_option("#move-worker", "cedar")
    page.click("#preview-move")
    page.click("#confirm-move")
    page.click("#next-event")
    page.reload()
    page.click(TASK)
    expect(page.locator("#overlay")).to_contain_text("Resumed on Cedar")
    page.locator("#run summary").click()
    expect(page.locator("#run")).to_contain_text("Build host")
    expect(page.locator("#run")).to_contain_text("Approved move · Cedar")


def participation(page):
    page.click("#open-devices")
    page.click("#apply-revision")
    page.select_option("#worker-mode", "Explicit only")
    page.click("#review-worker")
    page.click("#confirm-worker")
    page.select_option("#route", "Disconnected")
    page.select_option("#worker-mode", "Paused")
    page.click("#review-worker")
    page.click("#confirm-worker")
    expect(page.locator("#device-detail")).to_contain_text("Applied: Explicit only")
    expect(page.locator("#device-detail")).to_contain_text("Changes queued")
    page.select_option("#route", "Encrypted relay")
    expect(page.locator("#device-detail")).to_contain_text("Applied: Paused")
    page.click("#back-stage")
    page.click("#stage-action")
    page.select_option("#placement", "build")
    expect(page.locator("#placement-note")).to_contain_text("Resume worker")
    page.keyboard.press("Escape")
    page.fill("#composer", "Verify preview routing")
    page.press("#composer", "Enter")
    page.locator('#orbit-crew [data-task="ORB-26"]').click()
    page.click('[data-action="board"]')
    page.get_by_text("Verify preview routing", exact=True).click()
    expect(page.locator("#overlay")).to_contain_text("Pinned · Build host · Held")


def store_recovery(page):
    page.keyboard.press("Control+k")
    page.fill("#search-input", "damaged")
    page.click('[data-action="store-recovery-damaged"]')
    expect(page.locator("#overlay")).to_contain_text("Orbist can't read its saved data")
    expect(page.locator("#overlay-title")).to_be_focused()
    expect(page.locator("#sr-main")).to_have_text("Restore a backup…")
    page.click("#sr-main")
    expect(page.locator("#sr-chooser")).to_be_visible()
    expect(page.locator("[data-sr-pick]").first).to_contain_text("UTC")
    page.locator("[data-sr-pick]").first.click()
    expect(page.locator("#sr-confirm")).to_be_visible()
    expect(page.locator("#sr-confirm")).to_contain_text("42 readable records")
    expect(page.locator("#sr-confirm")).to_contain_text("Pair devices again")
    page.click("#sr-confirm-yes")
    expect(page.locator("#sr-status")).to_contain_text("Restored backup")


if __name__ == "__main__":
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(executable_path=which("chromium"))
        for journey in (settings_navigation, limits_and_routing, narrow_navigation_real_fonts, settings_search, keyboard_search, appearance_preview, automation_preview, connection_recovery, secret_confirmation, account_actions, usage_filters, unavailable_remote_pages, composer_placement, device_scope, updates, keyboard, legacy, managed_limits, configuration, preferences, move, stop, devices, approval, participation, store_recovery):
            errors = []
            page = start(browser, errors)
            try:
                journey(page)
            finally:
                page.close()
                assert not errors, errors
            print(journey.__name__, "passed")
        browser.close()
