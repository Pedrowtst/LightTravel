// LightTravel. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
//! The pages that the trial opens in browsers, and a program such as AIs write them.

/// Two fields and a button. It sends what was written when the button is pressed.
pub const FORM: &str = r##"<!doctype html><meta charset="utf-8"><title>Grid test</title>
<body style="font: 22px system-ui; margin: 60px">
<p><label>Your name <input id="name" style="font: inherit"></label></p>
<p><label>Your city <input id="city" style="font: inherit"></label></p>
<p><button id="send" style="font: inherit">Send it</button></p>
<p id="end"></p>
<script>
send.onclick = () => {
  end.textContent = "Thank you!";
  fetch("/", { method: "POST", body: JSON.stringify([name_(), city.value]) });
};
const name_ = () => document.getElementById("name").value;
</script>"##;

/// A page to draw on, to roll a ball with held keys, and to carry a card into a box. It writes down what it noticed.
pub const PLAYGROUND: &str = r##"<!doctype html><meta charset="utf-8"><title>Grid test playground</title>
<style>
  body { font: 20px system-ui; margin: 20px; user-select: none }
  canvas { border: 4px solid #7048e8; display: block; margin: 12px 0 }
  #road { position: relative; width: 600px; height: 60px; background: #eee }
  #road i { position: absolute; width: 24px }
  #ball { height: 24px; border-radius: 12px; background: #e03131; top: 10px; left: 20px }
  #goal { height: 10px; background: #2f9e44; top: 44px; left: 431px }
  #card, #box { display: inline-block; padding: 14px 22px }
  #card { background: #f2c14e }
  #box { margin-left: 200px; border: 2px dashed #888 }
</style>
<div>Drawing area</div>
<canvas id="paper" width="600" height="320"></canvas>
<div id="road"><i id="ball"></i><i id="goal"></i></div>
<p><span id="card" draggable="true">Yellow card</span><span id="box">Put it here</span></p>
<p><button id="done" style="font: inherit">I am done</button> <span id="end"></span></p>
<p><input id="words" aria-label="Some words" style="font: inherit"></p>
<script>
if (location.search === "?mail") document.title = "Mail";
const log = { lines: [], keys: [], carried: 0, dropped: 0, noticed: [] }, pen = paper.getContext("2d"), down = {};
let line = null, x = 20;
const at = e => [Math.round(e.offsetX), Math.round(e.offsetY)];
const note = what => log.noticed.push([Date.now() / 1000, `the page: ${what}`]);
onfocus = () => note("has the keyboard");
onblur = () => { note("has lost the keyboard"); for (const key in down) delete down[key] };  // as in most games
document.onvisibilitychange = () => note(document.visibilityState);
paper.onpointerdown = e => { log.lines.push(line = [at(e)]); pen.beginPath(); pen.moveTo(...at(e)) };
paper.onpointermove = e => {
  if (!(e.buttons & 1)) return line = null;
  for (const c of line ? e.getCoalescedEvents() : []) { line.push(at(c)); pen.lineTo(...at(c)); pen.stroke() }
};
paper.onpointerup = () => line = null;
onkeydown = e => {
  if (e.repeat) return down[e.key] && down[e.key].again++;
  log.keys.push(down[e.key] = { key: e.key, again: 0, from: performance.now(), seconds: 0 });
  note(`${e.key} goes down, the ball is at ${x}`);
};
onkeyup = e => {
  note(`${e.key} comes up, the ball is at ${x}`);
  if (!down[e.key]) return;
  down[e.key].seconds = (performance.now() - down[e.key].from) / 1000;
  delete down[e.key];
};
requestAnimationFrame(function roll() {
  x = Math.max(0, Math.min(576, x + 2 * (!!down.ArrowRight - !!down.ArrowLeft)));
  ball.style.left = x + "px";
  requestAnimationFrame(roll);
});
card.ondragstart = e => { log.carried++; e.dataTransfer.setData("text", "card") };
box.ondragover = e => e.preventDefault();
box.ondrop = e => { e.preventDefault(); log.dropped++; box.textContent = "It is here" };
done.onclick = () => {
  end.textContent = "Thank you!";
  fetch("/", { method: "POST", body: JSON.stringify({ ...log, ball: x, words: words.value }) });
};
</script>"##;

/// Rolls the ball of the playground to its mark.
pub const ROLL: &str = r##"
# Rolls the red ball to the green mark
def away():
    ball, goal = things("#e03131", least=100), things("#2f9e44", least=100)
    return goal[0].x - ball[0].x if ball and goal else 0
while look():
    if abs(away()) > 60:
        hold("right" if away() > 0 else "left")
        continue
    release()
    settle()
    if abs(away()) < 4:
        stop("it is there")
    press("right" if away() > 0 else "left")
"##;
