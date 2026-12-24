// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! Programs that an AI writes for one window: what they see, what they may do, and how they end.

use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex};

use lighttravel_eyes::Part;
use lighttravel_hands::No;
use lighttravel_judge::{Choice, Trouble};
use lighttravel_script::{Map, Script, Value};
use lighttravel_windows::Window;
use serde_json::json;

use super::made_up::{Made, Oracle, choice, stop_after};
use crate::Eye;
use crate::program::{Played, Start, keys_in, known, own_words, play, powers};

fn board(things: serde_json::Value) -> Made {
    Made::new(serde_json::from_value(json!({"size": [300, 200], "ground": "#ffffff", "things": things})).unwrap())
}

/// A small game: the keys move a red ball, and blue ones lie there.
fn table() -> Made {
    let steps = json!({"left": [-10, 0], "right": [10, 0], "up": [0, -10], "down": [0, 10]});
    board(json!([
        {"color": "#1e5adc", "size": [20, 20], "at": [150, 60], "food": true},
        {"color": "#1e5adc", "size": [20, 20], "at": [150, 160], "food": true},
        {"color": "#dc2828", "size": [20, 20], "at": [50, 60], "steps": steps},
    ]))
}

/// How a program is started, if not in the usual way.
struct How {
    seconds: f64,
    area: Part,
    scale: f64,
    origin: (i32, i32),
    part: Option<Part>,
    judge: Option<Arc<Oracle>>,
    theirs: fn(f64) -> bool,
    memory: Map,
    stop: &'static AtomicBool,
}

impl Default for How {
    fn default() -> Self {
        How {
            seconds: 2.0,
            area: (0, 0, 300, 200),
            scale: 1.0,
            origin: (0, 0),
            part: None,
            judge: None,
            theirs: |_| false,
            memory: Map::default(),
            stop: Box::leak(Box::new(AtomicBool::new(false))),
        }
    }
}

fn play_as(made: &Made, text: &str, how: &mut How) -> Played {
    let script = Script::new(text).unwrap_or_else(|no| panic!("{no}\n{text}"));
    let (clock, theirs) = (made.clock.clone(), how.theirs);
    let begun = clock.now();
    let eye = Eye::new(made, how.area, Box::new(move || Ok(theirs(clock.now() - begun)))).unwrap();
    let last = Arc::new(made.draw(made.clock.now()));
    let shown = ((last.width as f64 / how.scale) as usize, (last.height as f64 / how.scale) as usize);
    let start = Start {
        eye,
        hands: made,
        window: Window(7),
        last,
        scale: how.scale,
        origin: how.origin,
        keys: keys_in(&script),
        seconds: how.seconds,
        stop: how.stop,
        judge: how.judge.clone().map(|judge| judge as _),
        touch: &mut |_, _, _| {},
        part: how.part,
        shown,
    };
    play(&script, &mut how.memory, start)
}

fn play_in(made: &Made, text: &str) -> Played {
    play_as(made, text, &mut How::default())
}

fn play_for(made: &Made, text: &str, seconds: f64) -> Played {
    play_as(made, text, &mut How { seconds, ..How::default() })
}

/// Its notes, without the seconds.
fn notes(played: &Played) -> Vec<&str> {
    played.notes.iter().map(|note| note.split_once("] ").unwrap().1).collect()
}

fn did(made: &Made) -> Vec<String> {
    made.did.borrow().clone()
}

#[track_caller]
fn has(text: &str, part: &str) {
    assert!(text.contains(part), "{part:?} is not in\n{text:?}");
}

// --- playing ------------------------------------------------------------------------------------------------------

#[test]
fn it_plays_a_game_to_the_end() {
    let made = table();
    let played = play_for(
        &made,
        r##"
# Eats all the blue ones
def step(a, b):
    return "right" if b.x > a.x + 4 else "left" if b.x < a.x - 4 else "down" if b.y > a.y + 4 else "up"
while look():
    food = things("#1e5adc")
    if not food:
        stop("all eaten")
    me = things("#dc2828")[0]
    press(step(me, min(food, key=lambda f: f.y)))
"##,
        9.0,
    );
    assert_eq!((&*played.run.trouble, &*played.why, played.run.keys), ("all eaten", "all eaten", 20));
    assert!(played.run.delays.len() > 10, "each picture was answered");
}

#[test]
fn it_tells_what_was_never_there() {
    let played = play_in(
        &table(),
        r##"
while look():
    red, green, food = things("#dc2828"), things("#12b456"), things("#1e5adc")
    if seconds() > 0.7:
        break
"##,
    );
    assert!(
        played
            .afterwards
            .starts_with(" It never found #12b456. Nothing on the display changed while it ran.\nIn the end:")
    );
    assert_eq!(played.broke, 5);
    let text =
        "while look(0.02):\n    things(\"#1e5a90\"), things(\"#dc2828\", inside=[0, 0, 9, 9]), things(\"#ffee11\")";
    assert_eq!(
        play_for(&table(), text, 0.3).afterwards,
        " It never found #1e5a90 (the closest there was #1e5adc), #dc2828 \
        from 0,0 to 9,9 (There was one of 20x20 at 50,60, so make that area larger, or leave it out), #ffee11. Nothing on \
        the display changed while it ran."
    );
    has(
        &play_in(&table(), "look()\nthings(\"#dc2828\", least=5000)").afterwards,
        "#dc2828 (There was one of 20x20 at 50,60, so use a smaller least)",
    );
    let mut how = How {
        memory: [("a", 1)].map(|(a, b)| (Value::from(a), Value::Int(b))).into_iter().fold(
            Map::default(),
            |mut map, (a, b)| {
                map.put(a, b).ok();
                map
            },
        ),
        ..How::default()
    };
    let played = play_as(
        &table(),
        "while look():\n    press(\"right\")\n    if things(\"#dc2828\")[0].x > 200: break",
        &mut how,
    );
    assert_eq!(played.afterwards, "\nIn the end: memory = {'a': 1}");
}

#[test]
fn the_place_beside_the_area_is_the_one_that_was_meant() {
    // A model cut off the bowl of a game by a few pixels, and was told of a title bar in the same colour.
    let made = board(json!([
        {"color": "#16202e", "size": [300, 14], "at": [150, 7]}, {"color": "#16202e", "size": [60, 10], "at": [130, 185]},
        {"color": "#1f2020", "size": [20, 8], "at": [50, 116]}, // closer, but of another colour that is only like it
    ]));
    has(
        &play_in(&made, "look()\nthings(\"#16202e\", inside=[0, 120, 300, 178])").afterwards,
        "#16202e from 0,120 to 300,178 (There was one of 60x10 at 130,185, so make",
    );
}

#[test]
fn it_is_told_that_nothing_ever_rests_there() {
    let falling = || board(json!([{"color": "#1e5adc", "size": [14, 14], "at": [50, 0], "falls": 120}]));
    has(
        &play_for(&falling(), "while look(): settle()", 2.5).afterwards,
        " Of that time, settle() took 2 seconds, because something always moves here.",
    );
    let played = play_for(&falling(), "while look():\n    wait(0.3)", 1.5);
    assert_eq!(played.afterwards, " Of that time, wait() took 1 seconds.");
}

#[test]
fn it_keeps_some_moments_from_the_whole_run() {
    let falling = || board(json!([{"color": "#1e5adc", "size": [14, 14], "at": [50, 0], "falls": 120}]));
    let played = play_for(&falling(), "while look(): pass", 40.0);
    assert!((6..=12).contains(&played.film.len()));
    let moments: Vec<f64> = played.moments.iter().map(|(at, _)| *at).collect();
    assert_eq!(moments.len(), 4);
    assert!(moments[0] < 12.0 && moments[3] > 28.0 && moments.is_sorted(), "{moments:?}");
    assert!(moments.windows(2).all(|both| (5.0..15.0).contains(&(both[1] - both[0]))), "evenly: {moments:?}");
    assert!(play_for(&falling(), "while look(): pass", 1.0).moments.is_empty(), "the last picture says it all");
}

#[test]
fn places_are_those_of_the_screenshot_that_the_ai_has() {
    // It saw the whole screen at half its size, with the window at 40, 20.
    let made = table();
    let mut how = How { area: (20, 10, 280, 190), scale: 2.0, origin: (40, 20), ..How::default() };
    let played = play_as(
        &made,
        r##"
look()
ball = things("#dc2828")[0]
note(ball.x, ball.y, ball.width, ball.height, ball.size, color(ball), is_color(ball.x, ball.y, "#dd2929"))
click(ball)
drag([ball, (90, 50)])
"##,
        &mut how,
    );
    assert_eq!(notes(&played), ["45 40 10 10 100 #dc2828 True"]);
    assert_eq!(did(&made), ["click 1050,560 left 1", "draw 1050,560 1140,580 in 5 steps and 0.0510 s"]);
}

#[test]
fn look_alikes_are_found_by_an_example_from_the_screenshot() {
    let played = play_in(
        &table(),
        r##"
look()
note(sorted([(t.x, t.y) for t in like([135, 45, 165, 75])]))
press("down")
look()
note(len(things("#1e5adc", inside=[100, 100, 300, 200])), len(things("#1e5adc", least=500)))
"##,
    );
    assert_eq!(notes(&played), ["[(150, 60), (150, 160)]", "1 0"]);
}

fn with_texts() -> Made {
    board(json!([
        {"color": "#010101", "size": [60, 14], "at": [50, 27], "text": "Points: 12"},
        {"color": "#020202", "size": [50, 14], "at": [45, 87], "text": "Level 3"},
    ]))
}

#[test]
fn it_reads() {
    let played = play_in(
        &with_texts(),
        r##"
look()
note(read([0, 0, 100, 50]), numbers(read([0, 0, 100, 50])), [(w.text, w.x) for w in words()])
"##,
    );
    assert_eq!(notes(&played), ["Points: 12 [12] [('Points: 12', 50), ('Level 3', 45)]"]);
}

#[test]
fn numbers_are_those_that_stand_there_and_not_those_of_the_place() {
    // Sonnet 5.6 wrote numbers([50, 128, 135, 162]) for the points of a game, and got 50 for as long as it played.
    let played = play_in(
        &with_texts(),
        r##"
look()
note(numbers([0, 0, 100, 50]), numbers((0, 60, 100, 100)), numbers(words()[0]), numbers(words()))
note(numbers("x1, y22"), numbers(7.5), numbers([1, 2, 3]), numbers([]), numbers([200, 0, 250, 40]))
"##,
    );
    assert_eq!(notes(&played), ["[12] [3] [12] [12, 3]", "[1, 22] [7.5] [1, 2, 3] [] []"]);
}

#[test]
fn what_it_keeps_is_there_in_the_next_run() {
    let mut how = How::default();
    let text = "memory['tries'] = memory.get('tries', 0) + 1\nnote(memory)";
    play_as(&table(), text, &mut how);
    assert_eq!(notes(&play_as(&table(), text, &mut how)), ["{'tries': 2}"]);
}

#[test]
fn a_text_is_a_place_too() {
    // Every model writes click("Play again") at some time. The reader may join it with what stands beside it.
    let made = board(json!([
        {"color": "#010101", "size": [250, 12], "at": [135, 106], "text": "Press Play again to go on"},
        {"color": "#020202", "size": [200, 12], "at": [120, 16], "text": "Points: 3 Play again"},
        {"color": "#030303", "size": [70, 12], "at": [55, 46], "text": "Level 3"},
    ]));
    let played = play_in(
        &made,
        r##"
note([(w.text, w.x, w.width) for w in words("play AGAIN")], len(words()), len(words([0, 0, 280, 60])))
note(click("Play again"), click("Stop"), click(words("points")[0]))
"##,
    );
    assert_eq!(notes(&played), ["[('Play again', 170, 100), ('Play again', 120, 100)] 3 2", "True False True"]);
    assert_eq!(did(&made), ["click 1170,516 left 1", "click 1055,516 left 1"]);
    has(&played.afterwards, " It never found “Stop”.");
}

#[test]
fn it_can_begin_with_what_is_there() {
    let played = play_in(&table(), "note(len(things(\"#1e5adc\")))");
    assert_eq!((notes(&played), &*played.run.trouble), (vec!["2"], ""));
}

#[test]
fn an_area_for_all_that_names_no_other() {
    let mut how = How { part: Some((0, 0, 100, 200)), ..How::default() };
    let played = play_as(
        &table(),
        r##"
look()
note(len(things("#1e5adc")), len(things("#1e5adc", inside=[100, 0, 300, 200])), len(things("#dc2828")))
"##,
        &mut how,
    );
    assert_eq!(notes(&played), ["0 2 1"]);
}

#[test]
fn keys_can_stay_down() {
    let made = table();
    play_in(&made, "hold(\"left\", \"up\"); hold(\"up\"); press(\"a\", seconds=0.05); hold()");
    assert_eq!(did(&made), ["hold left+up", "hold up", "hold up+a", "hold up", "hold"]);
}

#[test]
fn a_button_can_stay_down() {
    let made = table();
    let played = play_in(&made, "click(5, 5, seconds=0.5)\nclick(5, 5)");
    assert_eq!(
        (did(&made), played.run.clicks),
        (vec!["hold_button 1005,505 0.5".into(), "click 1005,505 left 1".into()], 2)
    );
}

// --- exploring ------------------------------------------------------------------------------------------------------

/// A game that moves on by itself: a bowl on the ground, drops that fall, and a wall on the left.
fn unknown(change: serde_json::Value) -> Made {
    let mut bowl = json!({"color": "#16202e", "size": [60, 12], "at": [40, 186], "room": [40, 260],
        "runs": {"left": -200, "right": 200}});
    let has_drops = change.get("drops").is_none_or(|drops| drops.as_bool() == Some(true));
    change
        .as_object()
        .unwrap()
        .iter()
        .filter(|(name, _)| *name != "drops")
        .for_each(|(name, value)| bowl[name] = value.clone());
    let mut things = vec![];
    if has_drops {
        things
            .extend((0..4).map(
                |i| json!({"color": "#1e5adc", "size": [14, 14], "at": [57 + 60 * i, 20 + 57 * i], "falls": 120}),
            ));
    }
    things.push(json!({"color": "#3c3c3c", "size": [300, 20], "at": [150, 10]}));
    things.push(bowl);
    board(things.into())
}

fn explore(text: &str, change: serde_json::Value) -> (Vec<String>, Played) {
    let made = unknown(change);
    let played = play_for(&made, text, 20.0);
    assert_eq!((&*played.run.trouble, made.down.borrow().len()), ("", 0));
    (notes(&played).into_iter().map(String::from).collect(), played)
}

#[test]
fn a_bowl_that_the_arrow_keys_move() {
    let (notes, played) = explore("explore()", json!({}));
    assert_eq!(
        notes,
        [
            "By itself: #1e5adc 14x14 and 2 more go down 120 a second.",
            "right: #16202e 60x12 went right by 50 to 90,186.",
            "left: #16202e 60x12 went left by 50 to 90,186.", // the wall was in the way before
            "It moves as long as the key is down, about 200 a second, and a short press moves it by 8.",
            "Nothing moved with up, down, space, the mouse.",
        ]
    );
    assert!(played.looks > 9 && played.run.delays.is_empty());
}

#[test]
fn a_figure_that_goes_one_step_with_each_press() {
    // An AI that knew such games believed that it slides on, whatever it was shown.
    let steps = json!({"left": [-40, 0], "right": [40, 0]});
    let (notes, _) = explore("explore()", json!({"steps": steps, "runs": {}, "drops": false, "at": [150, 186]}));
    assert_eq!(
        notes,
        [
            "Nothing moves by itself.",
            "left: #16202e 60x12 went left by 40 to 110,186.",
            "right: #16202e 60x12 went right by 40 to 150,186.",
            "Each press is one step of about 40, and then it stands still.",
            "Nothing moved with up, down, space, the mouse.",
        ]
    );
}

#[test]
fn a_bowl_that_follows_the_mouse() {
    let (notes, _) = explore("explore()", json!({"mouse": true, "drops": false, "runs": {}}));
    assert_eq!(
        notes,
        [
            "Nothing moves by itself.",
            "mouse to 75,100: #16202e 60x12 went right by 50 to 90,186.",
            "mouse to 225,100: #16202e 60x12 went right by 120 to 210,186.",
            "Nothing moved with left, right, up, down, space.",
        ]
    );
}

#[test]
fn other_keys_when_the_arrows_do_nothing() {
    let (notes, _) = explore("explore()", json!({"runs": {"a": -200, "d": 200}, "at": [150, 186]}));
    assert_eq!(
        notes[1..3],
        ["a: #16202e 60x12 went left by 50 to 100,186.", "d: #16202e 60x12 went right by 50 to 150,186."]
    );
    has(&notes[4], "space");
}

#[test]
fn only_the_keys_that_were_named() {
    let (notes, _) = explore("explore(\"x\", \"enter\")", json!({"runs": {"x": 200}, "drops": false}));
    has(&notes[1], "x: #16202e 60x12 went right");
    assert_eq!(notes[3..], ["Nothing moved with enter."]);
}

#[test]
fn the_usual_ones_when_an_ai_has_guessed_wrong() {
    let (notes, _) = explore("explore(\"w\", \"enter\")", json!({"drops": false}));
    has(&notes[1], "right: #16202e 60x12 went right");
    has(&notes[2], "left: #16202e 60x12 went left");
    assert_eq!(notes[4..], ["Nothing moved with w, enter, up, down, space, the mouse."]);
}

#[test]
fn nothing_does_anything() {
    let (notes, _) = explore("explore()", json!({"runs": {}, "drops": false}));
    assert_eq!(
        notes,
        [
            "Nothing moves by itself.",
            "Nothing moved with left, right, up, down, space, the mouse, w, a, s, d. Perhaps it has not begun yet, needs a \
         click first, or other keys: explore(\"e\", \"enter\") tries those.",
        ]
    );
}

#[test]
fn something_takes_another_colour() {
    let (notes, _) = explore("explore(\"x\")", json!({"then": [0.85, "#12a594"], "drops": false}));
    assert_eq!(notes[1], "x: #16202e 60x12 is gone; #12a594 60x12 is new at 40,186.");
}

#[test]
fn the_card_says_so() {
    let script = Script::new("explore()").unwrap();
    assert_eq!(keys_in(&script), ["left", "right", "up", "down", "space", "w", "a", "s", "d"]);
    assert_eq!(powers(&script), "It can move its mouse and press Left, Right, Up, Down, Space, W, A, S, D.");
}

// --- what each of a few keys did, because an AI sees only how it ends ------------------------------------------------

/// A figure that goes 40 at a time, a wall below, something to eat on the right, and perhaps rain.
fn steps(text: &str, more: serde_json::Value) -> Vec<String> {
    let mut things = vec![
        json!({"color": "#5a5a5a", "size": [260, 20], "at": [150, 90]}),
        json!({"color": "#1e5adc", "size": [24, 24], "at": [130, 60], "food": true}),
    ];
    things.extend(more.as_array().unwrap().iter().cloned());
    things.push(
        json!({"color": "#dc2828", "size": [30, 30], "at": [50, 60], "steps": {"left": [-40, 0], "right": [40, 0]}}),
    );
    let played = play_in(&board(things.into()), text);
    assert_eq!(played.run.trouble, "");
    let mut lines = played.steps.lines().map(String::from);
    let first = lines.next();
    assert!(first.is_none_or(|first| first == "What each of them did, one after the other:"));
    lines.collect()
}

#[test]
fn a_row_of_keys() {
    let lines = steps(
        "for key in [\"down\", \"down\", \"right\", \"right\", \"left\"]:\n    press(key)\n    settle()",
        json!([]),
    );
    assert_eq!(
        lines,
        [
            "down: no change, 2 times.",
            "right: #dc2828 30x30 went right by 40 to 91,61.",
            "right: #dc2828 30x30 went right by 40 to 131,61; #1e5adc 24x24 is gone.",
            "left: #dc2828 30x30 went left by 40 to 91,61.",
        ]
    );
}

#[test]
fn without_a_rest_they_belong_together() {
    let lines = steps("press(\"right\", 2)\npress(\"left\")", json!([]));
    let wanted = "right 2 times, left: #dc2828 30x30 went right by 40 to 91,61; #1e5adc 24x24 is gone.";
    assert_eq!(lines, [wanted], "nor did it wait for the last one, and is told all the same");
}

#[test]
fn what_falls_by_itself_is_left_out() {
    let rain = json!([{"color": "#14a014", "size": [24, 24], "at": [262, 110], "falls": 40}]);
    let lines = steps("for key in [\"right\", \"down\", \"left\", \"down\"]:\n    press(key)\n    wait(0.2)", rain);
    assert_eq!(
        lines,
        [
            "right: #dc2828 30x30 went right by 40 to 91,61.",
            "down: nothing moved.",
            "left: #dc2828 30x30 went left by 40 to 51,61.",
            "down: nothing moved.",
        ]
    );
}

#[test]
fn clicks_too() {
    assert_eq!(
        steps("click(130, 60)\nwait(0.1)\nclick(5, 190)", json!([])),
        ["click 130,60: no change.", "click 5,190: no change."]
    );
}

#[test]
fn what_is_written_newly() {
    // In most games, that is where the points and the lives stand. The text changes with the second key.
    let lives = |text: &str, color: &str, from: f64, until: f64| json!({"color": color, "size": [70, 10], "at": [235, 11], "text": text, "from": from, "until": until});
    let more = json!([lives("Lives 3", "#010101", 0.0, 0.25), lives("Lives 2", "#020202", 0.25, 99.0)]);
    let lines = steps("for key in [\"down\", \"right\", \"right\"]:\n    press(key)\n    settle()", more);
    assert_eq!(
        lines,
        [
            "down: no change.",
            "right: #dc2828 30x30 went right by 40 to 91,61; it now says “Lives 2”.",
            "right: #dc2828 30x30 went right by 40 to 131,61; #1e5adc 24x24 is gone.",
        ]
    );
}

#[test]
fn nobody_wants_to_read_all_of_a_reflex() {
    for text in ["for i in range(41): press('up')", "for k in ['left', 'up', 'right', 'down']: press(k)", "note(1)"] {
        assert_eq!(steps(text, json!([])), Vec::<String>::new(), "{text}");
    }
    assert_eq!(steps("explore()", json!([])), Vec::<String>::new(), "that tells it by itself");
}

// --- limits ---------------------------------------------------------------------------------------------------------

#[test]
fn an_area_that_is_none() {
    has(&play_in(&table(), "read('Play')").run.trouble, "an area is [left, top, right, bottom], and not 'Play'");
    has(
        &play_in(&table(), "things('#fff', inside=[150, 60, 120, 90])").run.trouble,
        "bottom], and in [150, 60, 120, 90] nothing is in sight",
    );
}

#[test]
fn it_can_only_press_what_the_card_says() {
    let made = table();
    let played = play_in(&made, "press(\"up\")\nkey = \"do\" + \"wn\"\npress(key)");
    has(&played.run.trouble, "Line 3: it cannot press “down”");
    assert_eq!(did(&made), ["tap up"]);
}

#[test]
fn no_key_stays_down_however_it_ends() {
    for (text, ends) in [
        ("hold(\"left\")\nx = 1 / 0", "Line 2"),
        ("hold(\"left\")\nstop(\"enough\")", "enough"),
        ("hold(\"left\")\nwhile look(): pass", ""),
        ("hold(\"left\")\nwait(9)", ""),
    ] {
        let made = table();
        let played = play_for(&made, text, 0.2);
        assert_eq!(did(&made), ["hold left", "hold"], "{text}");
        has(&played.run.trouble, ends);
    }
}

#[test]
fn not_even_when_lighttravel_itself_makes_a_mistake() {
    let (made, mut how) = (table(), How::default());
    let played = play_as(&made, "memory[1] = 2\nhold(\"left\")\nwait(0.05)\nscroll(\"down\", 13)", &mut how);
    assert_eq!(did(&made), ["hold left", "hold"]);
    assert_eq!(played.run.trouble, "LightTravel itself made a mistake in this program, so it ended.");
    assert_eq!(how.memory.len(), 1);
}

#[test]
fn the_person_comes_first() {
    // While they click or type in that window, it lets go and leaves everything alone.
    let made = table();
    let mut how = How { theirs: |now| 0.05 < now && now < 0.4, ..How::default() };
    let played = play_as(
        &made,
        r##"
hold("left")
wait(0.1)
note(press("right"), click(5, 5))
look()
note(seconds() > 0.35, press("up"))
"##,
        &mut how,
    );
    assert_eq!(notes(&played), ["False False", "True True"]);
    assert_eq!(did(&made), ["hold left", "hold", "tap up"]);
}

#[test]
fn it_leaves_alone_what_needs_the_persons_ok() {
    let made = board(json!([{"color": "#010101", "size": [80, 12], "at": [150, 60], "text": "Send invoice"}]));
    has(&play_in(&made, "look()\nclick(150, 60)").run.trouble, "“Send invoice” needs the person's OK");
    for text in ["type('powershell -c 1')", "type('two\\nlines')", "type('a\u{200b}b')", "type('')"] {
        assert!(play_in(&made, text).run.trouble.starts_with("Line 1"), "{text}");
    }
    assert_eq!(did(&made), Vec::<String>::new());
    play_in(&made, "type('it\\'s \"é\" \\\\ ü🙂')");
    assert_eq!(did(&made), ["type it's \"é\" \\ ü🙂"]);
}

#[test]
fn time_is_up() {
    let played = play_for(&table(), "while look(): pass\nnote('last words', press('up'))", 0.2);
    assert_eq!((notes(&played), &*played.run.trouble), (vec!["last words False"], ""));
    assert!(played.run.seconds < 0.4);
    let made = table();
    made.clock.look.set(1e-5);
    let played = play_for(&made, "while True:\n    look()", 0.2); // one that does not listen
    assert!(played.run.seconds < 2.3 && did(&made).is_empty(), "{}", played.run.seconds);
}

#[test]
fn an_area_in_the_order_of_another_maker() {
    // Google's models learn boxes as [top, left, bottom, right], and mix both orders in one program.
    let made = board(json!([{"color": "#16202e", "size": [60, 10], "at": [130, 185]}]));
    has(
        &play_in(&made, "look()\nthings(\"#16202e\", inside=[180, 100, 190, 160])").afterwards,
        "#16202e from 180,100 to 190,160 (There was one of 60x10 at 130,185. Your area seems to be [top, left, bottom, \
         right], but it has to be [left, top, right, bottom]).",
    );
}

#[test]
fn a_large_area_says_nothing_about_how_somebody_counts() {
    // A game, in which nothing falls yet. Only its button has a colour like that of what will fall.
    let game = board(json!([{"color": "#1f5fe0", "size": [36, 12], "at": [73, 26]}])); // 1200 x 800 for the AI
    let text = "look()\nthings(\"#1f7ae0\", near=30, inside=[60, 200, 740, 780])";
    let played = play_as(&game, text, &mut How { scale: 0.25, ..How::default() });
    has(&played.afterwards, "so make that area larger, or leave it out");
    assert!(!played.thousandths, "{}", played.afterwards);
}

#[test]
fn an_area_in_thousandths_of_the_picture() {
    // The cheapest model from Google counted like that in each of eight runs, and missed by a tenth.
    let counts = "You seem to count from 0 to 1000, and your picture was 1200 wide and 800 high.";
    let turns = "Your area seems to be [top, left, bottom, right], but it has to be [left, top, right, bottom].";
    for (at, size, area, says) in [
        ((130, 85), (60, 10), "[380, 400, 480, 450]", format!("at 520,340. {counts}")),
        ((75, 150), (10, 10), "[730, 230, 770, 270]", format!("at 300,604. {turns} {counts}")),
    ] {
        let made = board(json!([{"color": "#16202e", "size": size, "at": at}])); // the AI's picture of it is 1200 x 800
        let text = format!("look()\nthings(\"#16202e\", inside={area}, least=5)");
        let played = play_as(&made, &text, &mut How { scale: 0.25, ..How::default() });
        has(&played.afterwards, &says);
        assert!(played.thousandths);
        assert!(!play_as(&made, "look()\nthings(\"#16202e\")", &mut How { scale: 0.25, ..How::default() }).thousandths);
    }
    let text = "look()\nthings(\"#16202e\", inside=[200, 900, 400, 950])";
    has(
        &play_as(&table(), text, &mut How { scale: 0.25, ..How::default() }).run.trouble,
        "nothing is in sight, because your picture is 1200 wide and 800 high",
    );
}

#[test]
fn the_example_in_the_documentation() {
    let page = include_str!("../../../../docs/how-it-works.md");
    let text = page.split("```python\n").nth(1).unwrap().split("```").next().unwrap();
    let script = Script::new(text).unwrap();
    script.check(&known()).unwrap();
    assert_eq!(script.title, "Catch the yellow drops and keep away from the blue ones");
    assert_eq!(keys_in(&script), ["left", "right"]);
}

#[test]
fn the_person_stops_it() {
    let (made, mut how) = (table(), How { seconds: 5.0, ..How::default() });
    stop_after(&made.clock, 0.1, how.stop);
    let played = play_as(&made, "while True:\n    for i in range(9): x = i\n    look()", &mut how);
    assert!(played.run.seconds < 0.3);
}

#[test]
fn the_window_goes() {
    let made = table();
    let why = made.why.clone();
    made.clock.after(0.1, move || *why.borrow_mut() = "The window was closed.".into());
    assert_eq!(play_for(&made, "while look(): pass", 5.0).run.trouble, "The window was closed.");
}

#[test]
fn it_is_told_that_its_picture_is_old() {
    let made = table();
    made.clock.look.set(1e-5);
    let text = "look()\nwhile seconds() < 5:\n    x = color(5, 5)";
    has(&play_for(&made, text, 9.0).run.trouble, "Line 3: this still reads an old picture. Use look()");
}

#[test]
fn places_outside() {
    let made = table();
    for text in [
        "click(400, 50)",
        "x = color(-5, 5)",
        "x = things('#ffffff', inside=[400, 0, 500, 50])",
        "drag([[5, 5], [5, 400]])",
        "click(None)",
        "x = things('red')",
        "click()",
        "click(1, 2, 3)",
        "drag([[5, 5]])",
        "x = like([0, 0, 3, 3])",
        "x = like(5)",
        "x = like([0, 0, 40, 40])",
        "press()",
        "x = is_color()",
        "wait('a')",
    ] {
        let played = play_in(&made, &format!("look()\n{text}"));
        assert!(played.run.trouble.starts_with("Line 2: "), "{text}: {}", played.run.trouble);
    }
    assert_eq!(did(&made), Vec::<String>::new());
}

#[test]
fn the_hands_may_have_to_give_up() {
    let made = table();
    made.refuses.borrow_mut().extend([No::Late("busy".into()), No::Unreachable("That window is gone.".into())]);
    let played = play_in(&made, "note(press(\"up\"))\npress(\"up\")\nnote(\"not here\")");
    assert_eq!((notes(&played), &*played.run.trouble), (vec!["False"], "Line 2: That window is gone."));
}

#[test]
fn notes_stay_short() {
    let played = play_in(&table(), "for i in range(300): note('n', i // 2)\nnote('x' * 999)");
    let notes = notes(&played);
    assert_eq!((notes.len(), notes[0], notes[58], notes[59]), (60, "n 0", "n 149", &*"x".repeat(240)));
}

#[test]
fn an_own_word_goes_before_that_of_lighttravel() {
    let script =
        Script::new("def look(): return 1\ndef distance(a, b): return 2\ndef click(x): pass\nlook()\nclick(1)")
            .unwrap();
    assert_eq!(own_words(&script), ["click", "look"]);
}

// --- the quick model --------------------------------------------------------------------------------------------------

fn oracle(answers: Vec<(&str, Choice)>) -> Arc<Oracle> {
    let answers = answers.into_iter().map(|(about, choice)| (about.to_string(), choice)).collect();
    Arc::new(Oracle { answers: Mutex::new(answers), ..Oracle::default() })
}

fn pointing(sure: f64) -> Choice {
    Choice { area: Some((140.0, 50.0, 20.0, 20.0)), ..choice(&[&["B2"]], sure) }
}

#[test]
fn the_quick_model_answers() {
    let made = table();
    let judge =
        oracle(vec![("Which way is free?", choice(&[&["left"]], 0.9)), ("Click the blue door.", pointing(0.9))]);
    let played = play_as(
        &made,
        r#"
look()
note(ask("Which way is free?", ["left", "right"]))
door = find("the blue door")
note(door.x, door.y)
click(door)
"#,
        &mut How { judge: Some(judge.clone()), ..How::default() },
    );
    assert_eq!((notes(&played), &*played.run.trouble), (vec!["left", "150 60"], ""));
    assert_eq!(did(&made), ["click 1150,560 left 1"]);
    assert_eq!(*judge.asked.lock().unwrap(), ["Which way is free?", "Click the blue door."]);
}

#[test]
fn the_same_question_about_the_same_picture() {
    // It costs time and money, so it is asked once. What takes the model long does not make the picture old.
    let judge = oracle(vec![("Which way?", choice(&[&["left"]], 0.9)), ("Click the door.", pointing(0.9))]);
    judge.troubles.lock().unwrap().push(Trouble::Busy(4.0));
    let played = play_as(
        &table(),
        r#"
look()
for i in range(4):
    ask("Which way?", ["left", "right"])
    ask("Which way is free?", ["left", "right"])
    ask("Which way?", ["left", "right"], inside=[0, 0, 100, 100])
note(find("the door").x)
"#,
        &mut How { judge: Some(judge.clone()), seconds: 9.0, ..How::default() },
    );
    assert_eq!((notes(&played), &*played.run.trouble), (vec!["150"], ""), "and after a pause it is asked again");
    let asked = judge.asked.lock().unwrap();
    assert_eq!(asked.iter().filter(|question| question.starts_with("Which")).count(), 4, "{asked:?}");
    assert!((played.run.paused - 4.0).abs() < 0.01);
}

#[test]
fn it_saw_something_but_not_where() {
    let judge = oracle(vec![("Click a stone.", pointing(0.4)), ("Click a car.", choice(&[], 0.9))]);
    let how = &mut How { judge: Some(judge), ..How::default() };
    let played = play_as(&table(), "look()\nnote(find('a stone'), find('a car'))", how);
    assert_eq!(notes(&played), ["None None"]);
    has(&played.afterwards, "It never found “a stone” (the quick model saw it, but was not sure where. If there are ");
    assert!(played.afterwards.ends_with(", with inside), “a car”."), "{}", played.afterwards);
}

#[test]
fn without_one_it_says_so() {
    has(
        &play_in(&table(), "look()\nask('Which?', ['a', 'b'])").run.trouble,
        "Line 2: find() and ask() need the quick model",
    );
}

#[test]
fn a_model_that_fails_is_named() {
    let judge = oracle(vec![]);
    judge.troubles.lock().unwrap().push(Trouble::NoAnswer("ReadTimeout".into()));
    let played =
        play_as(&table(), "look()\nask('Which?', ['a', 'b'])", &mut How { judge: Some(judge), ..How::default() });
    assert_eq!(played.run.trouble, "Line 2: Test did not answer (ReadTimeout).");
}

// --- the card --------------------------------------------------------------------------------------------------------

#[test]
fn what_it_can_do() {
    for (text, says) in [
        ("note(1)", "It only looks."),
        ("click(1, 2)", "It can click."),
        ("press('left')\nhold('ArrowUp', ' ')", "It can press Left, Up, Space."),
        (
            "way = 'left'\nif way == 'no key': type('a')\ndrag([[1, 2], [3, 4]])\npress(way)",
            "It can click and type and press Left, A.",
        ),
        ("press('ctrl+z')\npress('F5')", "It can press Ctrl+Z, F5."),
    ] {
        assert_eq!(powers(&Script::new(text).unwrap()), says, "{text}");
    }
}

#[test]
fn keys_that_no_program_gets() {
    // Those that lead out of the window, and those that close it or lock the computer.
    let text = "
for k in ['win+r', 'win', 'win+q', 'ctrl+esc', 'alt+f4', 'win+l', 'ctrl+enter', 'ctrl+z', 'enter', 'delete', '']:
    press(k)
";
    assert_eq!(keys_in(&Script::new(text).unwrap()), ["ctrl+z", "enter", "delete"]);
    assert_eq!(keys_in(&Script::new("x = 'left'").unwrap()), Vec::<String>::new());
}

#[test]
fn words_that_are_no_keys() {
    // The card once said that a program can press ":", because it stood in a note.
    let text = r#"
def state(tag):
    line = tag + ": " + " ".join(words()) + f" - {tag}, "
    note(line + "x", "b" if tag else "c")
    return line.split(";")
for k in ["left", "up"]:
    press(k)
state("start")
"#;
    assert_eq!(keys_in(&Script::new(text).unwrap()), ["left", "up"]);
    let text = r#"note("a" if press("up") else "b", "c" + str(hold("w")))"#;
    assert_eq!(keys_in(&Script::new(text).unwrap()), ["up", "w"]);
}

#[test]
fn a_way_that_is_put_together() {
    // Each of these letters is pressed in the end, so the card has to name it and the program may press it.
    let text = "
way = \"\" + \"w\"
way = way + \"a\"
way += \"s\"
way = f\"{way}d\"
for key in way + \" \":
    press(key)
press(\" \")
";
    let mut keys = keys_in(&Script::new(text).unwrap());
    keys.sort();
    assert_eq!(keys, [" ", "a", "d", "s", "w"]);
}
