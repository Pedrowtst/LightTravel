# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Plays small stories between a person, the voice assistant and a server that behaves like Gemini Live.

make.py plays them with the Python version, over a real web socket and with Google's own library, and writes down what
the server heard and what the person saw. The tests in crates/voice/src/stories.rs play the same ones.

A story is a list of steps:
    person EVENT        the person does something on the bar
    mic NUMBERS         the microphone hears 40 ms of each of these numbers
    connect             the next connection comes and says who it is, and gets its answer
    knock               the same without an answer
    refuse STATUS       the next connection gets this number instead of a web socket
    say MESSAGE         what the server says
    raw TEXT            the same, but it can be nonsense
    hear KIND           until the server has heard the next one of this kind: text, result, sound or end
    see COMMAND STATE   until the bar has got the next one of these
    still STATE         a moment later, the bar still says this and nothing newer
    close CODE WORDS    the server ends the connection, or it just breaks off with "drop"
    closed              until the other side has ended it
    busy                until a tool has begun that takes long
    look                until the person sees that the screen is being shared
    wait SECONDS
"""


def text(words: str) -> list:
    return ["person", {"event": "user_text", "text": words}]


def button(event: str, **more) -> list:
    return ["person", {"event": event, **more}]


def call(name: str, id: str = "c1", **args) -> dict:
    return {"id": id, "name": name, "args": args}


def calls(*all_: dict) -> list:
    return ["say", {"toolCall": {"functionCalls": list(all_)}}]


def content(**what) -> list:
    return ["say", {"serverContent": what}]


def said(words: str, **more) -> list:
    return content(outputTranscription={"text": words}, **more)


def spoken(words: str, **more) -> list:
    return content(inputTranscription={"text": words, **more})


def sound(numbers: int) -> dict:
    import base64

    return {"parts": [{"inlineData": {"mimeType": "audio/pcm;rate=24000", "data": base64.b64encode(bytes([numbers]) * 960).decode()}}]}


DONE = content(turnComplete=True)
OPEN = call("open_app", target="Calculator")
CLOSE = call("window_control", action="close", window_title="Notes", review="Close Notes without saving?")
BEGIN = [text("Open the calculator now."), ["connect"], ["hear", "text"]]
HANDLE = ["say", {"sessionResumptionUpdate": {"newHandle": "h1", "resumable": True}}]
END = ["see", "assistant_done", None]
QUIET = ["see", "status", "LISTENING"]  # which it says a moment after the last sound
TAKEN = [["see", "status", "ACTING"]] * 2  # once by the bar, and once when the sentence waits for a picture

STORIES = {
    "a tool, and silence when it is done": [*BEGIN, calls(OPEN), ["hear", "result"], said("All done!", turnComplete=True), END],
    "asked twice in one breath": [*BEGIN, calls(OPEN, OPEN | {"id": "c2"}), ["hear", "result"], ["hear", "result"], said("All done!", turnComplete=True), END],
    "asked twice one after the other": [
        *BEGIN, calls(OPEN), ["hear", "result"], calls(OPEN | {"id": "c2"}), ["hear", "result"], calls(call("open_app", "c3", target="Paint")),
        ["hear", "result"], DONE, END,
    ],
    "a no ends it": [
        *BEGIN, calls(call("open_app", target="blocked")), ["hear", "result"], calls(OPEN | {"id": "c2"}, CLOSE | {"id": "c3"}),
        ["hear", "result"], ["hear", "result"], said("Shall I try another way?", turnComplete=True), END,
    ],
    "the screen cannot ask for anything": [
        button("toggle_mic"), ["connect"], ["look"], calls(OPEN), ["hear", "result"], said("All done!", turnComplete=True), END,
    ],
    "stopped in the middle of the work": [
        *BEGIN, calls(call("open_app", target="slow"), CLOSE | {"id": "c2"}), ["busy"], button("stop_action"), ["closed"],
    ],
    "a question": [
        text("What is eight times seven?"), ["connect"], ["hear", "text"], said("Fifty"), said("-six."), content(generationComplete=True),
        ["say", {"usageMetadata": {"totalTokenCount": 812, "responseTokensDetails": [{"modality": "AUDIO", "tokenCount": 9}]}}], DONE, END,
        ["wait", 0.3], text("Quanto é dois mais dois?"), ["hear", "text"], content(modelTurn={"parts": [{"text": "hm", "thought": True}, {"text": "Quatro."}]}), DONE, END,
    ],
    "a step that fails": [*BEGIN, calls(call("open_app", target="missing")), ["hear", "result"], said("Sorry.", turnComplete=True), END],
    "a step that fails, and what is missing": [
        *BEGIN, calls(call("open_app", target="missing")), ["hear", "result"], said("Which app do you mean?", turnComplete=True), END,
    ],
    "it goes on with the session": [
        *BEGIN, HANDLE, DONE, END, ["say", {"goAway": {"timeLeft": "50s"}}], ["closed"], ["wait", 0.2], text("Open it again"), ["connect"],
        ["hear", "text"], DONE, END,
    ],
    "it has to go in the middle of a turn": [
        *BEGIN, HANDLE, calls(OPEN), ["hear", "result"], ["say", {"goAway": {"timeLeft": "50s"}}], said("All done!"), DONE, ["closed"],
        ["connect"], ["wait", 0.1],
    ],
    "it has to go before the model has begun": [
        *BEGIN, HANDLE, ["say", {"goAway": {"timeLeft": "50s"}}], ["wait", 0.2], calls(OPEN), ["hear", "result"], DONE, ["closed"], ["connect"],
    ],
    "typed right before it has to go": [
        *BEGIN, HANDLE, DONE, END, text("Open it again"), *TAKEN, ["say", {"goAway": {"timeLeft": "50s"}}], ["hear", "text"],
        calls(OPEN), ["hear", "result"], DONE, ["closed"], ["connect"],
    ],
    "typed right before it breaks off": [
        *BEGIN, HANDLE, DONE, END, text("Open it again"), *TAKEN, ["drop"], ["see", "status", "CONNECTING"], ["connect"],
        ["hear", "text"], DONE, END,
    ],
    "it has to go, and the turn does not end": [
        *BEGIN, HANDLE, said("Well"), ["say", {"goAway": {"timeLeft": "3s"}}], ["closed"], ["connect"],
    ],
    "it has to go, and a tool still works": [
        *BEGIN, HANDLE, calls(call("open_app", target="slow")), ["busy"], ["say", {"goAway": {"timeLeft": "3s"}}], ["closed"], ["connect"],
    ],
    "a session that cannot be resumed": [
        *BEGIN, HANDLE, ["say", {"sessionResumptionUpdate": {"resumable": False}}], DONE, END, ["say", {"goAway": {}}], ["closed"],
        ["connect"],
    ],
    "closed for a rule": [*BEGIN, HANDLE, DONE, END, ["close", 1008, "policy: too long"], ["see", "status", "CONNECTING"], ["connect"]],
    "it breaks off": [
        *BEGIN, ["drop"], ["see", "status", "CONNECTING"], text("Open the other one"), ["connect"], ["hear", "text"], DONE, END,
    ],
    "it says goodbye": [*BEGIN, HANDLE, ["close", 1000, ""], ["see", "status", "CONNECTING"], ["connect"]],
    "it breaks off while it asks": [
        *BEGIN, calls(CLOSE), ["see", "approval_request", None], ["drop"], ["see", "status", "CONNECTING"], ["connect"],
    ],
    "nonsense": [*BEGIN, ["raw", "what?"], ["see", "status", "CONNECTING"], ["connect"]],
    "a wrong key": [
        text("Open the calculator now."), ["knock"], ["close", 1007, "API key not valid. Please pass a valid API key."],
        ["see", "status", "ERROR"], ["still", "ERROR"],
    ],
    "no more for today": [
        *BEGIN, ["close", 1011, "You exceeded your current quota, please check your plan."], ["see", "status", "ERROR"], ["still", "ERROR"],
        text("Open calculator"), ["see", "status", "LISTENING"], ["still", "LISTENING"],
    ],
    "no more for today, in the middle of a talk": [
        button("toggle_mic"), ["connect"], ["look"], spoken("Tell me everything"), ["close", 1011, "You exceeded your current quota."],
        ["see", "status", "ERROR"], ["still", "ERROR"],
    ],
    "an error instead of an answer": [
        *BEGIN, ["say", {"error": {"code": 429, "message": "Slow down", "status": "RESOURCE_EXHAUSTED"}}], ["see", "status", "ERROR"],
        ["still", "ERROR"], text("What now?"), ["connect"], ["hear", "text"], said("Go on."), DONE, END,
    ],
    "an error that will pass": [
        *BEGIN, ["say", {"error": {"code": 503, "message": "Overloaded", "status": "UNAVAILABLE"}}], ["see", "status", "CONNECTING"],
        ["connect"],
    ],
    "not allowed": [text("Open the calculator now."), ["refuse", 403], ["see", "status", "ERROR"], ["still", "ERROR"]],
    "a server in trouble": [text("Open the calculator now."), ["refuse", 503], ["see", "status", "CONNECTING"], ["connect"], ["hear", "text"], DONE, END],
    "yes": [
        *BEGIN, calls(CLOSE), ["see", "approval_request", None], button("approval_response", approved=True), ["hear", "result"], DONE, END,
    ],
    "no": [
        *BEGIN, calls(CLOSE), ["see", "approval_request", None], button("approval_response", approved=False), ["hear", "result"],
        said("Should I do something else?"), DONE, END,
    ],
    "stopped while it asks": [*BEGIN, calls(CLOSE), ["see", "approval_request", None], button("stop_action"), ["closed"]],
    "paused": [
        *BEGIN, button("toggle_pause"), ["closed"], text("Open the calculator now."), ["connect"], ["hear", "text"], calls(OPEN),
        ["hear", "result"], said("Your actions are paused."), DONE, END, button("toggle_pause"),
    ],
    "something else meanwhile": [
        *BEGIN, calls(call("open_app", target="slow")), ["busy"], text("What time is it?"), ["closed"], ["connect"], ["hear", "text"],
        said("Noon."), DONE, END,
    ],
    "spoken": [
        button("toggle_mic"), ["connect"], ["look"], ["mic", [1, 2, 3]], ["hear", "sound"], ["hear", "sound"], ["hear", "sound"], spoken("What is "),
        spoken("this?", finished=True), content(modelTurn=sound(7)), said("A clock."), content(modelTurn=sound(8)), DONE, END, QUIET,
        button("toggle_mic"), ["hear", "end"],
    ],
    "spoken, and then interrupted": [
        button("toggle_mic"), ["connect"], ["look"], spoken("Tell me everything"), said("Once upon", modelTurn=sound(7)), content(interrupted=True),
        ["see", "status", "LISTENING"], spoken("What time is it?"), said("Noon.", modelTurn=sound(9)), DONE, END, QUIET,
    ],
    "voice goes off while it speaks": [
        button("toggle_mic"), ["connect"], ["look"], spoken("What is this?"), said("A clock", modelTurn=sound(7)), ["see", "status", "SPEAKING"],
        button("toggle_mic"), ["hear", "end"], said(" on the wall.", modelTurn=sound(8)), DONE, END,
    ],
    "typed while it speaks": [
        button("toggle_mic"), ["connect"], ["look"], spoken("Tell me everything"), said("Once upon", modelTurn=sound(7)),
        ["see", "status", "SPEAKING"], text("Open calculator"), ["closed"], ["connect"], ["hear", "text"], calls(OPEN), ["hear", "result"],
        DONE, END,
    ],
    "spoken while a tool works": [
        button("toggle_mic"), ["connect"], ["look"], text("Open the calculator now."), ["hear", "text"], calls(call("open_app", target="short")),
        ["busy"], spoken("What time is it?"), said("Noon.", modelTurn=sound(9)), DONE, END, QUIET, ["wait", 0.5], spoken("And where?"),
        said("Here.", modelTurn=sound(8)), DONE, END, QUIET,
    ],
    "it hears from the start": [["connect"], ["look"], ["mic", [5]], ["hear", "sound"], spoken("What is this?"), said("A clock.", modelTurn=sound(7)), DONE, END, QUIET],
    "no microphone": [button("toggle_mic"), END, *BEGIN, DONE, END],
    "no microphone from the start": [["connect"], text("Open the calculator now."), ["hear", "text"], DONE, END],
    "spoken words before the line is open": [button("toggle_mic"), ["knock"], ["mic", [1, 2]], ["wait", 0.1], ["answer"], ["look"], ["hear", "sound"], ["hear", "sound"]],
    "the word stop": [
        button("toggle_mic"), ["connect"], ["look"], HANDLE, spoken("Open the"), calls(call("open_app", target="slow")), ["busy"],
        content(interrupted=True), spoken("Stop!", finished=True), ["closed"], ["connect"],
    ],
    "a call taken back": [
        *BEGIN, calls(call("open_app", target="slow"), call("open_app", "c2", target="Paint")), ["busy"],
        ["say", {"toolCallCancellation": {"ids": ["c1"]}}], ["hear", "result"], DONE, END,
    ],
    "a call taken back when all is said": [
        *BEGIN, calls(call("open_app", target="slow")), ["busy"], DONE, ["wait", 0.2], ["say", {"toolCallCancellation": {"ids": ["c1"]}}], END,
    ],
    "two sentences before the line is open": [
        text("Open the calculator now."), ["knock"], text("Open the other one"), ["closed"], ["connect"], ["hear", "text"], DONE, END,
    ],
    "closed in the middle of the work": [*BEGIN, calls(call("open_app", target="slow")), ["busy"]],
    "it rests and wakes up": [
        *BEGIN, HANDLE, DONE, END, ["closed"], ["wait", 0.3], text("Open it again"), ["connect"], ["hear", "text"], DONE, END,
    ],
    "a model that thinks in the background": [
        *BEGIN, calls(OPEN), ["hear", "result"], content(turnComplete=True, interactionStatus="IN_PROGRESS"), ["wait", 0.2],
        calls(call("open_app", "c2", target="Paint")), ["hear", "result"], content(interactionStatus="IDLE"), END,
    ],
    "without the model": [
        ["see", "status", "LISTENING"], text("Open calculator"), ["see", "status", "LISTENING"], text("open settings"),
        ["see", "status", "LISTENING"], text("clear drawings"), ["see", "status", "LISTENING"], ["wait", 0.2],
    ],
    "without the model, and yes": [
        text("Open calculator"), ["see", "approval_request", None], button("approval_response", approved=True), ["see", "status", "LISTENING"],
        ["wait", 0.2],
    ],
    "without the model, and no": [
        text("Open calculator"), ["see", "approval_request", None], button("approval_response", approved=False), ["see", "status", "LISTENING"],
        ["wait", 0.2],
    ],
    "without the model, and stopped while it asks": [
        text("Open calculator"), ["see", "approval_request", None], button("stop_action"), ["see", "status", "LISTENING"], ["wait", 0.2],
    ],
    "without the model, while it is paused": [
        button("toggle_pause"), text("Open calculator"), END, ["see", "status", "LISTENING"], button("toggle_pause"), ["wait", 0.2],
    ],
    "without the model, and something else meanwhile": [
        ["see", "status", "LISTENING"], text("Open documents"), ["busy"], text("Open calculator"), ["see", "status", "LISTENING"],
        ["see", "status", "LISTENING"], ["wait", 0.2],
    ],
    "written on the screen": [
        text('Write "Try this" on screen'), ["see", "draw", None], ["see", "status", "LISTENING"], text("make it blue"), ["see", "style", None],
        ["see", "status", "LISTENING"], ["wait", 0.2],
    ],
    "a colour for nothing": [text("make it blue"), ["connect"], ["hear", "text"], DONE, END],
    "the model has to find it": [
        text("Circle Save and Export"), ["connect"], ["hear", "text"],
        calls(call("draw_on_screen", items=[{"shape": "circle", "x": 100, "y": 200, "w": 50, "h": 30}], duration_seconds=5)), ["hear", "result"],
        said("Here they are."), DONE, END, text("make it red"), ["see", "style", None], ["see", "status", "LISTENING"],
    ],
    "marks that make no sense": [
        text("Mark the corner"), ["connect"], ["hear", "text"], calls(call("draw_on_screen", items=[{"shape": "star", "x": 1, "y": 2}])),
        ["hear", "result"], calls(call("draw_on_screen", "c2")), ["hear", "result"], calls(call("dance", "c3")), ["hear", "result"], DONE, END,
    ],
    "the word stop, typed": [*BEGIN, text("Never mind."), ["closed"], ["wait", 0.2]],
    "voice is off": [button("toggle_mic"), END, *BEGIN, DONE, END],
}  # fmt: skip

SETTINGS = {
    "it rests and wakes up": {"standby": 0.7},
    "a model that thinks in the background": {"thinking": "low"},
    "voice is off": {"text_only": True},
    "typed right before it has to go": {"blind": True},
    "typed right before it breaks off": {"blind": True},
    "it hears from the start": {"voice": True},
    "no microphone": {"deaf": True},
    "no microphone from the start": {"voice": True, "deaf": True},
    "without the model, and yes": {"approval": "all"},
    "without the model, and no": {"approval": "all"},
    "without the model, and stopped while it asks": {"approval": "all"},
}
