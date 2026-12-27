//! Tests that really move the mouse and type, in a small window of their own.
//! They run one after another. Touching the keyboard meanwhile pauses the
//! agent, as it should, and fails them.
#![allow(clippy::unwrap_used, clippy::expect_used)]

mod common;

use common::*;
use dp_core::geometry::Point;
use dp_core::platform::{Desktop, Input, InputDriver, MouseButton};
use dp_core::protocol::{Request, Role, SessionState};
use dp_daemon::client::Client;
use dp_platform_windows::desktop::WindowsDesktop;
use dp_platform_windows::input::Injector;
use dp_platform_windows::testwin::{self, PASSWORD, TestWindow};
use serde_json::json;
use std::time::{Duration, Instant};

/// The mouse may move a little without pausing the agent, so that a nudge of
/// the desk does not fail a test. The takeover itself is tested through the
/// same path the hook uses.
const CONFIG: &str = "[safety]\nmouse_deadband = 100000\nconfirm_timeout_secs = 3\n";

struct Scene {
    env: Env,
    agent: Client,
    window: TestWindow,
    /// What `observe` says about the window.
    seen: String,
    state: u64,
}

impl Scene {
    async fn new(test: &str) -> Self {
        Self::with(test, "DeskPilot Test", CONFIG).await
    }

    async fn with(test: &str, title: &str, config: &str) -> Self {
        let env = Env::with_config(test, config);
        let agent = env.agent().await;
        let window = TestWindow::open(title, Point { x: 160, y: 160 }).unwrap();
        let mut seen = String::new();
        eventually("the window's controls to be listed", async || {
            seen = observe(&agent, json!({ "mode": "elements", "window": title }))
                .await
                .text;
            seen.contains("|Count|")
        })
        .await;
        let state = state_id(&seen);
        Self {
            env,
            agent,
            window,
            seen,
            state,
        }
    }

    fn id(&self, role: &str, name: &str) -> u64 {
        row(&self.seen, role, name).id
    }

    /// The text field, which has no name.
    fn edit(&self) -> Row {
        let mut edits: Vec<Row> = rows(&self.seen)
            .into_iter()
            .filter(|r| r.role == "edit" && !r.state.contains("password"))
            .collect();
        assert_eq!(edits.len(), 1, "{}", self.seen);
        edits.remove(0)
    }

    /// Where a point inside the window is in the state's image, which
    /// shows the whole monitor scaled down.
    fn in_image(&self, inside: Point) -> (i32, i32) {
        let count = row(&self.seen, "button", "Count");
        let scale = f64::from(count.bounds[2] - count.bounds[0]) / 120.0;
        let on_screen = self.window.count_button();
        let (x, y) = count.center();
        let at = self.window.on_screen(inside);
        let map = |screen: i32, image: i32| image + (f64::from(screen) * scale).round() as i32;
        (map(at.x - on_screen.x, x), map(at.y - on_screen.y, y))
    }

    async fn act(&self, steps: serde_json::Value) -> dp_core::tools::ToolReply {
        act(&self.agent, Some(self.state), steps).await
    }
}

#[tokio::test]
async fn clicks_and_types_and_returns_the_new_state() {
    let scene = Scene::new("click").await;
    let text = "Milk, 2 × eggs — ডিম ✓";
    let started = Instant::now();
    let reply = scene
        .act(json!([
            { "do": "click", "id": scene.id("button", "Count") },
            { "do": "double_click", "id": scene.id("button", "Count") },
            { "do": "type", "id": scene.edit().id, "text": text },
        ]))
        .await;
    println!("3 steps took {:?}\n{}", started.elapsed(), reply.text);
    assert!(!reply.is_error, "{}", reply.text);
    assert!(reply.text.starts_with("ok: 3 steps\n"), "{}", reply.text);
    assert_eq!(scene.window.events().counted, 3);
    assert_eq!(scene.window.text(), text);
    // The reply carries what changed, so no second look is needed.
    assert!(reply.text.contains(&format!("since state {}", scene.state)));
    assert!(reply.text.contains(text), "{}", reply.text);
    assert!(reply.text.contains("<screen untrusted=\"true\">"));

    // Replacing the text, and keys.
    let reply = scene
        .act(json!([
            { "do": "set_value", "id": scene.edit().id, "text": "second" },
            { "do": "keys", "id": scene.edit().id, "keys": "end shift+home delete" },
            { "do": "type", "text": "third" },
            { "do": "assert", "until": "text", "text": "third" },
        ]))
        .await;
    assert!(!reply.is_error, "{}", reply.text);
    assert_eq!(scene.window.text(), "third");
}

#[tokio::test]
async fn a_batch_stops_at_the_first_failure() {
    let scene = Scene::new("batch").await;
    let count = scene.id("button", "Count");
    let missing =
        json!({ "do": "click", "role": "button", "name": "No such button", "timeout_ms": 300 });
    let reply = scene
        .act(json!([{ "do": "click", "id": count }, missing, { "do": "click", "id": count }]))
        .await;
    println!("{}", reply.text);
    assert!(reply.is_error);
    assert!(reply.text.starts_with(
        "FAILED at step 2 of 3 (click): no button \"No such button\" in the active window\n\
         1 later steps did not run.\n"
    ));
    assert_eq!(scene.window.events().counted, 1);
    assert!(
        reply.text.contains("|Count|"),
        "the current state is missing"
    );

    // The same, marked as optional, is skipped; and names find elements.
    let mut optional = missing.clone();
    optional["if_exists"] = json!(true);
    let by_name = json!({ "do": "click", "role": "button", "name": "count" });
    let reply = scene.act(json!([by_name, optional, by_name])).await;
    assert!(!reply.is_error, "{}", reply.text);
    assert!(
        reply.text.contains("step 2 (click) skipped"),
        "{}",
        reply.text
    );
    assert_eq!(scene.window.events().counted, 3);

    // A mistake anywhere in the batch is found before anything runs.
    let reply = scene
        .act(json!([{ "do": "click", "id": count }, { "do": "keys", "keys": "ctrl+oops" }]))
        .await;
    assert!(
        reply.is_error && reply.text.starts_with("Step 2 (keys)"),
        "{}",
        reply.text
    );
    assert_eq!(scene.window.events().counted, 3);
}

#[tokio::test]
async fn a_moved_target_is_found_and_a_vanished_one_is_not_clicked() {
    let scene = Scene::new("moved").await;
    let count = scene.id("button", "Count");
    let old_place = scene.window.count_button();
    scene.window.move_count_button(Point { x: 520, y: 190 });
    assert_ne!(scene.window.count_button(), old_place);
    let reply = scene.act(json!([{ "do": "click", "id": count }])).await;
    assert!(!reply.is_error, "{}", reply.text);
    assert_eq!(scene.window.events().counted, 1);

    let reply = scene
        .act(json!([{ "do": "click", "id": 987_654_321 }]))
        .await;
    assert!(reply.is_error);
    assert!(
        reply.text.contains("element 987654321 no longer exists"),
        "{}",
        reply.text
    );
    // A state that is not known is refused as a whole.
    let reply = act(
        &scene.agent,
        Some(99_999),
        json!([{ "do": "click", "id": count }]),
    )
    .await;
    assert!(
        reply.is_error && reply.text.contains("too old"),
        "{}",
        reply.text
    );
    assert_eq!(scene.window.events().counted, 1);
}

/// A drag across the window that takes long enough to interrupt.
fn long_drag(scene: &Scene) -> (serde_json::Value, Point) {
    let (x, y) = scene.in_image(Point { x: 860, y: 230 });
    let (to_x, to_y) = scene.in_image(Point { x: 20, y: 240 });
    let end = scene.window.on_screen(Point { x: 20, y: 240 });
    (
        json!([{ "do": "drag", "x": x, "y": y, "to": [to_x, to_y] }]),
        end,
    )
}

async fn wait_for_press(window: &TestWindow) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while window.events().pressed == 0 {
        assert!(Instant::now() < deadline, "the drag never started");
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
}

#[tokio::test]
async fn taking_over_in_the_middle_of_a_drag_releases_the_button() {
    let scene = Scene::new("takeover").await;
    // A drag that is left alone lets go at the end, and the user's mouse is
    // put back where it was.
    let (drag, end) = long_drag(&scene);
    let before = WindowsDesktop.cursor().unwrap();
    let reply = scene.act(drag.clone()).await;
    assert!(!reply.is_error, "{}", reply.text);
    let after = WindowsDesktop.cursor().unwrap();
    assert!(
        (after.x - before.x).abs() <= 2 && (after.y - before.y).abs() <= 2,
        "{before:?} {after:?}"
    );
    let events = scene.window.events();
    assert_eq!((events.pressed, events.released), (1, 1));

    let user = scene.env.connect(Role::User).await;
    let (reply, paused_at) = tokio::join!(scene.act(drag), async {
        while scene.window.events().pressed < 2 {
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        let at = Instant::now();
        user.call(Request::Pause).await.unwrap();
        while scene.window.events().released < 2 {
            tokio::time::sleep(Duration::from_micros(200)).await;
        }
        println!("pause to button released: {:?}", at.elapsed());
        at
    });
    println!("pause to reply: {:?}\n{}", paused_at.elapsed(), reply.text);
    assert!(reply.is_error);
    assert!(reply.text.contains("the user took over"), "{}", reply.text);
    let stopped_at = WindowsDesktop.cursor().unwrap();
    assert!(stopped_at.x - end.x > 40, "the drag was not interrupted");
    // The agent cannot continue or undo the pause by any request it has.
    assert_eq!(
        status(&scene.agent).await.session,
        Some(SessionState::PausedByUser)
    );
    scene.agent.call(Request::ReleaseControl).await.unwrap();
    let reply = scene
        .act(json!([{ "do": "click", "id": scene.id("button", "Count") }]))
        .await;
    assert!(
        reply.is_error && reply.text.contains("taken over"),
        "{}",
        reply.text
    );
    assert_eq!(scene.window.events().counted, 0);
    assert_eq!(
        WindowsDesktop.cursor().unwrap(),
        stopped_at,
        "moved while paused"
    );
}

#[tokio::test]
async fn a_client_that_dies_in_the_middle_of_a_drag_leaves_nothing_held() {
    let scene = Scene::new("crash").await;
    let (drag, end) = long_drag(&scene);
    let (mut mcp, _) = McpClient::start(&scene.env);
    let seen = mcp.call(
        "observe",
        json!({ "mode": "elements", "window": "DeskPilot Test" }),
    );
    let state = state_id(seen["content"][0]["text"].as_str().unwrap());
    // Elements keep their place between states of the same window.
    mcp.begin(
        "tools/call",
        json!({ "name": "act", "arguments": { "state_id": state, "steps": drag } }),
    );
    wait_for_press(&scene.window).await;
    mcp.child.kill().unwrap();
    let killed = Instant::now();
    eventually("the button to be released", async || {
        scene.window.events().released == 1
    })
    .await;
    println!("client killed to button released: {:?}", killed.elapsed());
    assert!(
        WindowsDesktop.cursor().unwrap().x - end.x > 40,
        "the drag had finished"
    );
    eventually("the session to end", async || {
        let status = status(&scene.agent).await;
        status.agent_sessions == 1 && !status.controlled
    })
    .await;
    // The PC is free for the next session at once.
    let reply = scene
        .act(json!([{ "do": "click", "id": scene.id("button", "Count") }]))
        .await;
    assert!(!reply.is_error, "{}", reply.text);
}

#[tokio::test]
async fn a_risky_click_waits_for_a_real_click_and_is_denied_without_one() {
    let scene = Scene::new("confirm").await;
    let daemon = status(&scene.agent).await.pid;
    let delete = scene.id("button", "Delete");
    let started = Instant::now();
    let (reply, ()) = tokio::join!(scene.act(json!([{ "do": "click", "id": delete }])), async {
        // The question is the only one of its windows that is this wide.
        let mut question = None;
        eventually("the question to appear", async || {
            let windows = testwin::tool_windows(daemon);
            question = windows
                .into_iter()
                .find(|(_, area)| (300..=500).contains(&area.width()));
            question.is_some()
        })
        .await;
        let (window, area) = question.unwrap();
        println!("question shown after {:?} at {area:?}", started.elapsed());
        tokio::time::sleep(Duration::from_millis(700)).await;
        // Everything a program can do to press "Allow once": a click made by
        // software, and messages sent straight to the window.
        let allow = Point {
            x: area.right - 148 * area.width() / 500,
            y: area.bottom - 103 * area.width() / 500,
        };
        let click = [
            Input::Move(allow),
            Input::Button(MouseButton::Left, true),
            Input::Button(MouseButton::Left, false),
        ];
        assert!(Injector::default().send(&click, &|| true).unwrap());
        let (dx, dy) = (148 * area.width() / 500, 103 * area.width() / 500);
        let inside = ((area.height() - dy) << 16 | (area.width() - dx)) as isize;
        for message in [0x0201, 0x0202, 0x8001, 0x0100, 0x0111] {
            testwin::post(window, message, inside);
        }
    });
    println!("answered after {:?}: {}", started.elapsed(), reply.text);
    assert!(reply.is_error);
    assert!(
        reply.text.contains("the user did not approve"),
        "{}",
        reply.text
    );
    assert!(
        started.elapsed() >= Duration::from_secs(3),
        "denied before the time was up"
    );
    assert_eq!(scene.window.events().deleted, 0);
    assert!(
        testwin::tool_windows(daemon)
            .iter()
            .all(|(_, a)| !(300..=500).contains(&a.width()))
    );
    // Harmless steps still run afterwards.
    let reply = scene
        .act(json!([{ "do": "click", "id": scene.id("button", "Count") }]))
        .await;
    assert!(!reply.is_error, "{}", reply.text);
    assert_eq!(
        scene.window.events(),
        testwin::Events {
            counted: 1,
            ..Default::default()
        }
    );
}

#[tokio::test]
async fn passwords_and_blocked_windows_stay_private() {
    let scene = Scene::new("private").await;
    assert!(scene.seen.contains("password"), "{}", scene.seen);
    assert!(!scene.seen.contains(PASSWORD));
    let reply = scene
        .act(json!([{ "do": "wait_for", "until": "text", "text": PASSWORD, "timeout_ms": 300 }]))
        .await;
    assert!(
        reply.is_error && !reply.text.contains(PASSWORD),
        "{}",
        reply.text
    );
    drop(scene);

    let config = format!("{CONFIG}[privacy]\nblocked_titles = [\"vault\"]\n");
    let env = Env::with_config("blocked", &config);
    let agent = env.agent().await;
    let window = TestWindow::open("DeskPilot Vault", Point { x: 160, y: 160 }).unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    let reply = observe(&agent, json!({ "mode": "elements", "window": "Vault" })).await;
    assert!(reply.is_error, "{}", reply.text);
    let reply = observe(&agent, json!({ "mode": "elements" })).await;
    assert!(!reply.text.contains("Count"), "{}", reply.text);
    let reply = act(
        &agent,
        None,
        json!([{ "do": "focus_window", "window": "Vault" }]),
    )
    .await;
    assert!(reply.is_error, "{}", reply.text);
    assert_eq!(window.events().counted, 0);
}

#[tokio::test]
async fn annotations_instructions_and_clipboard() {
    let scene = Scene::new("extras").await;
    let daemon = status(&scene.agent).await.pid;
    let marks = json!({ "marks": [{ "kind": "circle", "id": scene.id("button", "Count"), "text": "here" }], "seconds": 1 });
    let reply = tool(
        &scene.agent,
        Request::Annotate(serde_json::from_value(marks).unwrap()),
    )
    .await;
    assert!(!reply.is_error, "{}", reply.text);
    assert!(reply.text.contains("Nothing was clicked"));
    assert_eq!(scene.window.events(), testwin::Events::default());
    // The overlay shows it, and removes it by itself.
    eventually("the annotation to show", async || {
        !testwin::tool_windows(daemon).is_empty()
    })
    .await;
    eventually("the annotation to expire", async || {
        testwin::tool_windows(daemon).is_empty()
    })
    .await;

    // Reading the clipboard takes the user's consent, which nobody gives.
    let read = json!({ "action": "read" });
    let started = Instant::now();
    let reply = tool(
        &scene.agent,
        Request::Clipboard(serde_json::from_value(read).unwrap()),
    )
    .await;
    assert!(
        reply.is_error && reply.text.contains("did not allow"),
        "{}",
        reply.text
    );
    assert!(started.elapsed() >= Duration::from_secs(3));

    // Writing replaces whatever is there, so only do it over plain text,
    // and put that back.
    if let Some(before) = WindowsDesktop.clipboard().unwrap() {
        let write = json!({ "action": "write", "text": "from the test ✓" });
        let reply = tool(
            &scene.agent,
            Request::Clipboard(serde_json::from_value(write).unwrap()),
        )
        .await;
        assert!(!reply.is_error, "{}", reply.text);
        let written = WindowsDesktop.clipboard().unwrap();
        WindowsDesktop.set_clipboard(&before).unwrap();
        assert_eq!(written.as_deref(), Some("from the test ✓"));
    } else {
        println!("clipboard write not tested: the clipboard holds something other than text");
    }
}
