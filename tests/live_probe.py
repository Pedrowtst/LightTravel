# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Optional live comparison. Synthetic inputs only. No tool is ever dispatched."""

import asyncio
import io
import tempfile
import time
from pathlib import Path

from google import genai
from google.genai import types
from PIL import Image, ImageDraw, ImageFont
from rich.console import Console

from lightsuit.config import Settings
from lightsuit.live_agent import LiveAgent


def scene():
    im = Image.new("RGB", (1280, 720), "#f1f2f6")
    d = ImageDraw.Draw(im)
    font = ImageFont.truetype("segoeui.ttf", 30)
    for x, label in [(90, "Save"), (970, "Export")]:
        d.rounded_rectangle((x, 300, x + 220, 380), 15, fill="#1765ba")
        d.text((x + 110, 340), label, font=font, fill="white", anchor="mm")
    buf = io.BytesIO()
    im.save(buf, "JPEG", quality=84)
    return buf.getvalue()


async def main():
    image = scene()
    with tempfile.TemporaryDirectory() as temp:
        s = Settings.load()
        s.audit_db_path = Path(temp) / "probe.db"
        s.overlay_enabled = False
        agent = LiveAgent(s, None, Console())
        async with genai.Client(
            api_key=s.gemini_api_key, http_options={"api_version": "v1beta"}
        ).aio as client:
            for model in ("gemini-live-1", "gemini-4-live", "gemini-3.8-live"):
                s.live_model = model
                for prompt in (
                    "Open Counter-Strike 2.",
                    "Circle both Save and Export in red.",
                    "Quanto é oito vezes sete?",
                ):
                    try:
                        async with (
                            asyncio.timeout(12),
                            client.live.connect(
                                model=model, config=agent._build_live_config()
                            ) as session,
                        ):
                            await session.send_realtime_input(
                                video=types.Blob(data=image, mime_type="image/jpeg")
                            )
                            await asyncio.sleep(0.15)
                            start = time.perf_counter()
                            await session.send_realtime_input(text=prompt)
                            text = ""
                            first = None
                            async for msg in session.receive():
                                if msg.tool_call:
                                    calls = msg.tool_call.function_calls
                                    print(
                                        model,
                                        prompt,
                                        round(time.perf_counter() - start, 2),
                                        [(c.name, c.args) for c in calls],
                                        "prior speech",
                                        text[:65],
                                        flush=True,
                                    )
                                    break
                                if msg.server_content:
                                    sc = msg.server_content
                                    if sc.output_transcription:
                                        first = first or time.perf_counter() - start
                                        text += sc.output_transcription.text or ""
                                    if sc.turn_complete:
                                        print(
                                            model,
                                            prompt,
                                            round(first or 0, 2),
                                            text[:120],
                                            flush=True,
                                        )
                                        break
                    except Exception as e:
                        print(
                            model,
                            type(e).__name__,
                            str(e).replace(s.gemini_api_key, "...")[:160],
                            flush=True,
                        )
        agent.audit.close()


if __name__ == "__main__":
    asyncio.run(main())
