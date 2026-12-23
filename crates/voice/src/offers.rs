// Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The tools that the model is offered, in the words that were found by measuring. From build_tool_declarations() in
//! tools.py, without the browser of NVIDIA's controllers.

use serde_json::{Value, json};

use crate::dialogue::changes;

pub fn offers(thinking: &str) -> Vec<Value> {
    // Calls that block are right for doing one thing after the other, which is the usual mode.
    let behavior = if thinking == "minimal" { "BLOCKING" } else { "NON_BLOCKING" };
    let field = |kind: &str, about: &str| json!({"type": kind, "description": about});
    let (text, number) = (|about| field("STRING", about), || json!({"type": "NUMBER"}));
    let (whole, yes) = (|about| field("INTEGER", about), |about| field("BOOLEAN", about));
    let object = |fields: Value, needs: &[&str]| match needs {
        [] => json!({"type": "OBJECT", "properties": fields}),
        needs => json!({"type": "OBJECT", "properties": fields, "required": needs}),
    };
    let places = json!({"type": "ARRAY", "items": object(json!({"x": number(), "y": number()}), &["x", "y"])});
    let offer = |name: &str, about: &str, mut fields: Value, needs: &[&str]| {
        if changes(name) {
            fields["review"] = text(
                "Only for a sensitive step. State exact effect, recipient or object for review in the user's language.",
            );
        }
        let mut offer = json!({"name": name, "description": about, "behavior": behavior});
        if fields != json!({}) {
            offer["parameters"] = object(fields, needs);
        }
        offer
    };
    let mark = json!({
        "shape": {"type": "STRING", "enum": ["point", "circle", "box", "underline", "text", "arrow", "line"]},
        "x": number(),
        "y": number(),
        "w": number(),
        "h": number(),
        "target": text("Verbatim text on the object. Include for accurate label positioning."),
        "text": {"type": "STRING"},
        "color": {"type": "STRING"},
        "points": places,
    });
    vec![
        offer(
            "draw_on_screen",
            "Mark several visible items in ONE call without clicking. Use point with text for an automatic arrow to a \
             control, circle, box, underline, text, or line/arrow with a list of points. All coordinates and sizes are \
             0..1000. x,y are centers. The client fits labels in open space. Use one scene per request.",
            json!({
                "items": {"type": "ARRAY", "items": object(mark, &["shape"])},
                "duration_seconds": number(),
                "replace": yes("Default true. False to add to prior marks."),
            }),
            &["items"],
        ),
        offer("clear_screen", "Clear Lightsuit's drawings and written answers.", json!({}), &[]),
        offer(
            "open_app",
            "Open an installed app, folder, game or website by name. Prefer this to clicking icons.",
            json!({"target": text("App name, game name, shortcut name, folder path, or URL to open.")}),
            &["target"],
        ),
        offer(
            "window_control",
            "Minimize, maximize, restore, focus or close a window by app or title. minimize_all shows the desktop.",
            json!({
                "action": text("One of: minimize, maximize, restore, focus, close, minimize_all."),
                "window_title":
                    text("Optional app or window title substring. Omit for the currently active app."),
            }),
            &["action"],
        ),
        offer(
            "click_coordinates",
            "Click a clearly visible target at x,y normalized 0 to 1000, measured from the upper left. Include its label.",
            json!({
                "x_norm": whole("Horizontal position 0..1000."),
                "y_norm": whole("Vertical position 0..1000."),
                "button": text("left (default), right, or middle."),
                "double_click": yes("True to double-click."),
                "label": text("Visible target label (e.g. 'Play', 'Search')."),
            }),
            &["x_norm", "y_norm", "label"],
        ),
        offer(
            "drag_along",
            "Hold the left mouse button from the first place through all others, normalized 0 to 1000, and let go. \
             Draws one line in a drawing app, moves a slider, swipes. Choose the tool and colour in that app first. \
             One call for each line.",
            json!({"points": places, "curve": yes("True for a round line through them.")}),
            &["points"],
        ),
        offer(
            "click_visual_target",
            "Find a small icon by appearance and click only if it is still in place. Use ONLY when an icon or tiny UI \
             button is too small or ambiguous for click_coordinates.",
            json!({
                "target_description": text("Clear visual description of the exact button, icon, or area to click."),
                "button": text("Mouse button: left (default), right, or middle."),
                "double_click": yes("True to double-click instead of single-click."),
            }),
            &["target_description"],
        ),
        offer(
            "type_text",
            "Rapidly type text cleanly (supports Unicode & Portuguese accents) into the currently focused field.",
            json!({
                "text": text("Exact text to type."),
                "press_enter": yes("True to press Enter immediately after typing."),
            }),
            &["text"],
        ),
        offer(
            "press_hotkey",
            "Instantly press a single key or keyboard shortcut (e.g. ['ctrl', 'c'], ['ctrl', 't'], ['ctrl', 'l'], \
             ['alt', 'tab'], ['enter'], ['escape']).",
            json!({"keys": {
                "type": "ARRAY",
                "items": {"type": "STRING"},
                "description": "List of key names to press together (or 1 key for a single press).",
            }}),
            &["keys"],
        ),
        offer(
            "scroll_screen",
            "Instantly scroll up, down, left, or right at normalized screen coordinates.",
            json!({
                "direction": text("One of: up, down, left, right."),
                "amount": whole("Scroll wheel ticks (default 4)."),
                "x_norm": whole("Horizontal point 0..1000 (default 500)."),
                "y_norm": whole("Vertical point 0..1000 (default 500)."),
            }),
            &["direction"],
        ),
        offer(
            "set_caption_style",
            "Recolor existing on-screen notes and ink when the user asks to change how your written words look (e.g. \
             'make the background green', 'white background with black text').",
            json!({
                "bg_color": text("Background hex color (e.g. '#121418', '#FFFFFF', '#16A34A')."),
                "text_color": text("Text hex color (e.g. '#F8FAFC', '#111827')."),
            }),
            &[],
        ),
        // These three needed NVIDIA's controllers in Python, and everybody has them here. So their names are gone.
        offer(
            "list_open_windows",
            "List currently open desktop windows.",
            json!({
                "query": text("Optional substring filter for window title."),
                "app": text("Optional application name filter."),
            }),
            &[],
        ),
        offer(
            "inspect_ui_elements",
            "Search actionable Windows UI Automation controls in the active or named window.",
            json!({
                "query": text("Element label or text to search for."),
                "window_title": text("Optional window title substring."),
            }),
            &["query"],
        ),
        offer(
            "ui_action",
            "Invoke a semantic Windows UI Automation action on a named control.",
            json!({
                "element_query": text("Visible label/name of the UI control."),
                "action": text("One of: press, invoke, focus, set_text, select, expand, collapse, click."),
                "text": text("Text to enter when action is set_text."),
                "window_title": text("Optional window title substring."),
            }),
            &["element_query", "action"],
        ),
    ]
}
