# How to help

## Try it and say how it went

This is the most useful thing by far, and it takes a few minutes. So far, only one person has used LightTravel.
So "it just worked" is news, and so is "it did nothing at all".

1. [Get LightTravel](README.md#get-it) and connect your AI app.
2. Pick something from [the list of open questions](README.md#a-lot-is-still-to-be-tested), or a small job of your own.
3. Right-click its symbol beside the clock and choose **Give feedback**. A form opens with the facts about
   your computer filled in. Nothing is sent before you press the button there.

The form is public. Please leave out names, mails and pictures of private things.

## Measure a model

Do you have a model on your own computer, or a key for one that is not in
[the table](README.md#which-models-work-best)? Get the source and run:

```
cargo run --release -p lighttravel-judge --example models -- model-name@http://127.0.0.1:11434/v1
```

Then paste the result into [this form](https://github.com/Pedrowtst/lightsuit/issues/new?template=model.yml).
The questions are made up, so nothing of your screen is sent.

## Change something

For anything bigger than a small repair, please open an issue first, so that nobody works for nothing.

```
git clone https://github.com/Pedrowtst/lightsuit
cd lighttravel
cargo test --workspace
```

You need [Rust](https://rustup.rs) for it, with the C++ build tools that its installer offers you. The tests need no model
and no key. Those that open windows, click or type run only on GitHub's machine, so they do not disturb you.
[How it works](docs/how-it-works.md) says where to find what, and [Working on LightTravel](docs/working-on-it.md) what proved
itself.

For every change, GitHub also starts a machine with a real desktop. There, a trial (`crates/trial`) works in
Notepad, Settings, Explorer, Chrome, Edge and Firefox the way an AI would. What it saw is attached to
[each run](https://github.com/Pedrowtst/lightsuit/actions) as pictures. If you repair something for one
program, that is the best place to show it.

What matters here:

- **Words are part of the product.** What people read is short, plain and true. It says what happens and not how clever it is.
- **Fast, and never guessed.** If you make something faster, say how you measured it. If something is not certain,
  LightTravel asks or stops.
- **The person comes first.** Nothing may take their mouse, their keyboard or their front window away while they work.
- **Little code.** No new library without a good reason. Remove what is no longer needed.
- **A test for every repair**, one that fails without it.
- **The first line of every file stays.** It names Pedro as the developer, and LightTravel cannot be built without it.
  A new file gets the same line, and its name goes into the list in `crates/app/credit.txt`. Git keeps your name
  with what you change.
- **Only your own work.** Nothing taken out of other companies' programs, also not from Skydive.

Any AI may help you write it, as long as you have read, understood and tried it yourself.

## Make a release

For those who maintain LightTravel: write what is new into `CHANGELOG.md`, change the number in
`Cargo.toml`, and push a tag such as `v0.6.1`. GitHub tests it, builds the package, installs it
on a clean computer, updates the version before to it, and publishes it only if all of that works. From then
on, every LightTravel offers it within a day.
