# What Lightsuit is built on

Lightsuit itself is under the [Apache licence 2.0](LICENSE). It stands on the work of others.

## In the download

**uv** by Astral, which gets Python and the libraries. It may be used under the MIT licence or the
Apache licence 2.0, whichever you choose. Its MIT licence:

> MIT License
>
> Copyright (c) 2025 Astral Software Inc.
>
> Permission is hereby granted, free of charge, to any person obtaining a copy
> of this software and associated documentation files (the "Software"), to deal
> in the Software without restriction, including without limitation the rights
> to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
> copies of the Software, and to permit persons to whom the Software is
> furnished to do so, subject to the following conditions:
>
> The above copyright notice and this permission notice shall be included in all
> copies or substantial portions of the Software.
>
> THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
> IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
> FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
> AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
> LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
> OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
> SOFTWARE.

## Fetched when it is installed

These come from their own makers through PyPI and are not part of this repository. `uv.lock` has
the exact versions.

| Library | For | Licence |
|---|---|---|
| Python | everything | PSF |
| PySide6 Essentials, shiboken6 (Qt) | the bar and the notes on screen | LGPL-3.0 (or GPL) |
| numpy | pictures of the screen | BSD-3-Clause and others |
| Pillow | pictures for AI models | MIT-CMU |
| mss | screen capture where the fast way is missing | MIT |
| pywin32 | shortcuts and Windows apps | PSF |
| winrt | reading text in pictures with Windows' own OCR | MIT |
| httpx | the quick model | BSD-3-Clause |
| google-genai | the voice assistant | Apache-2.0 |
| sounddevice (PortAudio) | the voice assistant | MIT |
| cryptography | the voice assistant's local connections | Apache-2.0 or BSD-3-Clause |
| pydantic, python-dotenv, rich | settings and messages | MIT, BSD-3-Clause, MIT |

The bar uses fonts that come with Windows (Segoe UI Variable, Segoe Fluent Icons). They are not
included here.

"Skydive", "ChatGPT" and "OpenAI" belong to OpenAI, "Gemini" to Google, "Claude" to Anthropic, "NOCA"
to NVIDIA, "Windows" to Microsoft. Lightsuit has nothing to do with these companies. Nothing in it
comes from their programs.
