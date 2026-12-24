# What LightTravel is built on

LightTravel itself is under the [Apache licence 2.0](LICENSE). It stands on the work of others. All of that is inside its two
programs, so nothing else is fetched when it is installed. [Cargo.lock](Cargo.lock) has the exact versions.

| Library | For | Licence |
|---|---|---|
| The standard library of Rust, by the Rust project | everything | Apache-2.0 (or MIT) |
| `windows`, `windows-core` and their parts, by Microsoft | talking to Windows | Apache-2.0 (or MIT) |
| `serde`, `serde_core`, `serde_json` and `itoa`, by Erick Tryzelaar, David Tolnay and others | messages and settings | Apache-2.0 (or MIT) |
| `memchr`, by Andrew Gallant and others | finding a sign in a text | Unlicense (or MIT) |
| `zmij`, by David Tolnay, after Victor Zverovich's Żmij | writing numbers | MIT |

The Apache licence is in [LICENSE](LICENSE). This is the MIT licence of `zmij`:

> Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
> documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
> rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
> persons to whom the Software is furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
> Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
> WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
> COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
> OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.

`proc-macro2`, `quote`, `serde_derive`, `syn`, `unicode-ident`, `windows-implement` and `windows-interface` help the compiler
and are not in the programs. The programs also contain Microsoft's C runtime, like everything that is built with its compiler.

The bar uses fonts that come with Windows (Segoe UI Variable, Segoe Fluent Icons). They are not
included here.

"Skydive", "ChatGPT" and "OpenAI" belong to OpenAI, "Gemini" to Google, "Claude" to Anthropic, "Windows" to Microsoft.
LightTravel has nothing to do with these companies. Nothing in it comes from their programs, apart from the libraries of
Microsoft that are named above.
