# What is new

The newest version is always at the same address:
https://github.com/Pedrowtst/LightTravel/releases/latest

## 0.6.0 (comes next)

**Lightsuit is called LightTravel now, and has a new symbol**: a drop of glass with a ray of light going through it. It is
alive. It fills with light when you speak, turns while it thinks, and points to where it is working. When you close it, it
flies back to your taskbar.

**It is written anew, in Rust.** It opens ten times as fast, and instead of 528 MB it takes 7 MB on your disk. On the same
machine at GitHub, before and after:

| | 0.5 | 0.6 |
|---|---:|---:|
| The download | 26 MB | 3 MB |
| On the disk | 528 MB | 7 MB |
| Installing it | 28 s | under 1 s |
| From opening it to a bar that you can use | 1.1 s | 0.1 s |
| Memory while it waits | 123 MB | 28 MB |
| The first answer to an AI app | 84 ms | 7 ms |

Both versions did the same work in Notepad, Settings, Explorer, Paint, Chrome, Edge and Firefox.

**If you have 0.5, get this one by hand.** An installed 0.5 cannot update itself to it. Remove Lightsuit first, under
**Installed apps** in the settings of Windows, then install LightTravel and connect your AI app once more. From this
version on, updates come by themselves again.

**You can work with Claude, ChatGPT and other AI apps without their chat**
- Say "work with me through LightTravel" once, or choose that from the menu of your AI app. Then you write or say what you
  want in the bar, and the AI of that session does it and answers there, with the model that you have chosen for it.

**Its own assistant is a new one**
- You ask, and it does it: it opens, clicks and types by itself, and comes back when it is done or when only you can
  decide. Before, it asked about nearly everything.
- "Open Paint" goes the way that you would go: into the search of the taskbar, letter by letter, and a click on what it
  finds. If there is no such app, it takes something like it in the browser.
- It listens until you have finished, also when you pause in the middle of a sentence, and it writes where nothing is covered
  that you read.
- Say "good night" to it, and it says good night. Say it to your children, and it keeps quiet.
- It draws well, and quickly. "Draw a lighthouse at sunset" takes about 20 seconds, with colours. "Now add a boat" works as well,
  because it knows what it has drawn.
- It works out what nobody has explained to it. Of 43 jobs that no AI had seen before, such as a game with unknown rules or a
  hunt through 58 invoices, it finished 42:
  https://github.com/Pedrowtst/LightTravel/blob/main/docs/tests.md#lighttravels-own-assistant
- Ask it to play a game, and it plays. It asks only when that could send or delete something.
- When your key has run out, it says so once, and another model goes on.
- What you say while it works does not stop it, unless it is meant to. "Wow, nice" is nothing, "and then add a sun" comes
  next, and "no, further left" counts at once.
- It writes, or it talks. It writes unless you choose otherwise, with the pen in the bar.
- With a key from Anthropic, Claude Sonnet 5.6 thinks for it. With only a free key from Google, Gemini does.
  [Which models are best, and why](docs/models.md). Keys lie in the Credential Manager of Windows, locked with your account, and
  in no file.

**Drawing**
- Every AI can draw shapes now, with `draw`: it describes them the way web pages do, and the pointer follows each outline as
  one stroke. A drawing goes on where it was when you have bumped into your mouse.

**Safer**
- Nobody can press a button with a very short line any more. LightTravel asks before a click on "Send", but a line that
  began and ended on that button got through.
- When news about an update arrived while an AI was asking for permission, its card got the buttons of the
  news. Whoever pressed "Update" there allowed the AI what it had asked for. Now each card keeps its own buttons.
- With NVIDIA's NOCA controllers installed, the voice assistant could press the buttons of LightTravel itself by
  their names, also "Allow". Now they are out of its reach.
- On Windows 11 24H2 and later, another window of the same program could get into an AI's picture when it opened
  above the one the AI works in, for example a second browser window. Now it never does, and open menus are in the picture.
- When an app takes long to say that it was pressed, LightTravel never presses there a second time. Before, that
  could have sent something twice.
- A small program that an AI writes could take all the memory of the computer in a single step, or begin a step
  that never ends, and then not even Stop helped. Such steps are refused now, and behind that Windows itself watches over
  two limits: LightTravel gets no more than 4 GB, and it is ended when nothing in it has moved for 40 seconds.
- An AI app and LightTravel prove to each other who they are before anything is said. Now each of them does it with its own
  name in the proof, so that no other program can pass on what one of them has said.

**When you talk to LightTravel yourself**
- It asks once whether it may hear you, before the first time. Windows sometimes has a microphone turned down so far that
  nothing arrives, or off. With your yes, LightTravel sets that right when you begin to talk, and tells you.
- When nothing at all comes from your microphone, it says so. Before, it just sat there.
- The five dots are gone. The drop of glass itself moves with your voice, also with a quiet one.

**Repaired on the way**
- LightTravel also opens on a computer that is slow or busy, for example right after Windows has started. Before, it gave
  up when its bar was not there after five seconds. An AI app now waits up to 50 seconds for it, and not only 12.
- No black window opens beside it any more, neither when you open LightTravel nor when an AI app starts it.
- If something does go wrong, the log says what it was.
- A click on the bar, such as on "Allow", leaves the keyboard where it is. Before, the window you were in lost it, and in
  Chrome and Edge the keys that the AI pressed after that never arrived.
- Keys also arrive in Chrome, Edge and all apps built like them when you turn to another window while an AI is at work
  there. A key that it holds down stays down.
- An AI that learns a game is also told about a new score when something has moved just above it or left of it.
- After its program, an AI is told what still moves by itself. Before, it could take a game for over that went on.
- In a program, `numbers([left, top, right, bottom])` gives the numbers that stand there. Before, it gave back those four, so a
  program that wanted to know its points always got the same.
- When a model names a field of a picture, the click lands on the thing in it. Before, it went to the middle, also where there
  was nothing.
- An AI that had named nearly the whole window got a wrong hint about how it counts places.
- A line that an AI draws in a browser no longer begins with a jump to where your mouse is. That happened to 7 lines of 1,000.
- In a program that an AI writes, `else` after a loop and several `except` do what they say.
- While you held Ctrl or Shift for another program, the first click of the AI could get it, too.
- With swapped mouse buttons, a left click of the AI was a right one.
- The mouse wheel did nothing in a window that had to come forward for it first.
- A long text went on after you had stopped the AI.
- A program that hangs no longer holds up LightTravel.
- Menus of programs such as VLC and OBS are menus for LightTravel now. Before, it clicked on what lies under them.
- "Open VS Code" opens it. Before, only the full name did. And "open the browser" opens yours, whichever that is.
- When you connect an app once more, what you have allowed there for good stays allowed. And when you disconnect ChatGPT, the
  notes that you have written into its settings below LightTravel's entry stay there.
- VS Code reads its tools in a new place, together with Copilot. LightTravel connects itself there now, and LM Studio is
  on the list, too.
- When you talk to LightTravel yourself, an error stays on the bar until you have read it. Before, "Ready" took its place at
  once. And no sentence gets lost any more while the line to Google is renewed.
- Opened from the unpacked download without installing it, LightTravel keeps its settings in that folder. Before, they ended up
  two folders further up.
- Browsers tell the names of the fields in a page only after a moment. Before, an AI that had looked too early never got
  them while nothing in the page moved.

**No longer there**
- NVIDIA's NOCA controllers. The assistant that you talk to uses your windows without them now, and has no tools of its own
  for web pages any more. AI apps are not affected.

## 0.5.0

**An AI can now find its way in things it has never seen**
- `react` takes a small program that the AI has written itself. It finds out the rules of a game by
  trying, and then plays it about a hundred times a second, on your computer and without a model.
- With the one word `explore()`, Lightsuit finds out for the AI what each key and the mouse move in a
  game that is new to it, whether a key is one step or a long way, and what moves by itself.
- When the AI has tried a few keys or clicks, it is told what each of them did.
- Afterwards the AI is told what the program never found, what never moved, where the time went, and
  what it looked like meanwhile. So it can do better the next time.
- `look` with an area also gives the exact colours there, with their places.
- Some AIs name every place from 0 to 1000. Lightsuit notices that, and from then on their pictures are
  exactly 1000 x 1000.

**More that it can do in a window**
- It draws, also round lines, in Paint and on web pages. Where that would drag something away, it puts it
  back and says so.
- It holds down keys, and the mouse button.
- It works in a tab that is not in front, and turns to it by itself.
- Keys stay down for 40 milliseconds. Many games never saw the shorter ones.

**Quick models on your own computer**
- Models that only decide, such as d1-2B, work through llama.cpp. How well they do on a graphics card has not been
  measured yet: `LIGHTSUIT_QUICK_URL` in the settings.

**Safer and clearer**
- An AI cannot type into the Start menu any more, from which anything can be started, and cannot open it with Ctrl+Esc or
  Win+Q either. It starts apps by their name, and you see which one.
- An AI that presses a key before it has seen a window is told to look first. The reason it got before was wrong.
- After a step, Lightsuit waits for a program that is still busy, with saving for example, before it takes the picture. If
  that takes longer than five seconds, it tells the AI that the picture may be old. So nothing is done twice.

**For everybody who wants to check it**
- Goals in everyday words, about things that no AI has seen before. The results, also the bad ones:
  https://github.com/Pedrowtst/LightTravel/blob/main/docs/tests.md#goals-that-no-ai-has-seen-before
- A real run as a film, drawn from its log

## 0.4.0

The first public version. It is a beta: it works on the computer it was made on and on a test machine
at GitHub, and it needs to be tried on many others.

**For AI apps**
- Any app that speaks MCP can use your Windows computer. Claude, ChatGPT and Codex, Cursor, VS Code,
  Antigravity and Claude Code are connected with one click from the tray.
- Four abilities instead of dozens: `look`, `act`, `react` and `show`. A plan of many steps runs in
  one go, so the AI is not asked again after every click.
- `react`: the AI states a rule once, and a quick model applies it to every new screen.

**For you**
- Your mouse and keyboard stay yours. The AI clicks and types straight into its own window, also
  while other windows cover it.
- A glass bar shows what happens, and asks before anything is sent, bought or deleted. Hold Esc to stop.
- An AI works in one window at a time and sees only that one.
- `show` points things out on your screen with notes that keep clear of the text.
- Talk to Lightsuit yourself with a Gemini key. This part is optional.

**For everybody who wants to check it**
- The test from OpenAI's Skydive page, rebuilt as a web page that anyone can play:
  https://pedrowtst.github.io/LightTravel/grid.html
- A matching game in which every click needs a thought: `lightsuit pairs`
- All results and how to repeat them: `docs/tests.md`

**Updates**
- Lightsuit looks for a newer version once a day, offers it once, and puts it in place while you go
  on working. If the new one does not start, the old one stays.
