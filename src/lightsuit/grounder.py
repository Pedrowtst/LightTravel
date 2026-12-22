# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Bounded visual UI grounding for small or unlabeled targets."""

from __future__ import annotations

import asyncio
import base64
import io

import numpy as np
from google import genai
from pydantic import BaseModel, Field

from .screen import Shot


class VisualTargetMatch(BaseModel):
    found: bool = Field(
        description="True if the target UI element is clearly visible in the screenshot."
    )
    x_norm: int = Field(
        default=500,
        ge=0,
        le=1000,
        description="Horizontal center of the target on a 0..1000 normalized scale (0=left, 1000=right).",
    )
    y_norm: int = Field(
        default=500,
        ge=0,
        le=1000,
        description="Vertical center of the target on a 0..1000 normalized scale (0=top, 1000=bottom).",
    )
    confidence: float = Field(
        default=0.0, ge=0.0, le=1.0, description="Confidence score 0.0..1.0."
    )
    label: str = Field(
        default="", description="Short visible label or name of the located target."
    )
    reason: str = Field(default="", description="Short reason if not found.")


def same_target(before: Shot, after: Shot, x_norm: float, y_norm: float) -> bool:
    """Avoid using a delayed model result after its target visibly moved."""
    spot = round(before.width * x_norm / 1000), round(before.height * y_norm / 1000)
    sizes = (before.width, before.height), (after.width, after.height)
    return sizes[0] == sizes[1] and same_spot(before, spot, after, spot)


def same_spot(
    before: Shot, spot: tuple[float, float], after: Shot, to: tuple[float, float]
) -> bool:
    """Whether two pictures show the same thing around a place, wherever it is in each."""
    x, y, to_x, to_y = map(round, (*spot, *to))
    left, right = min(x, to_x, 44), min(before.width - x, after.width - to_x, 44)
    up, down = min(y, to_y, 32), min(before.height - y, after.height - to_y, 32)
    if left + right < 8 or up + down < 8 or min(left, right, up, down) < 0:
        return False
    old = before.array()[y - up : y + down, x - left : x + right, :3].astype(np.int16)
    new = after.array()[to_y - up : to_y + down, to_x - left : to_x + right, :3]
    return np.abs(old - new).mean(axis=(0, 1)).max() < 10


def _grounding_jpeg(shot: Shot) -> str:
    """At most 1024 px wide. Normalized 0..1000 coordinates stay accurate to under 2 px."""
    buf = io.BytesIO()
    shot.image(1024).save(buf, format="JPEG", quality=74)
    return base64.b64encode(buf.getvalue()).decode("ascii")


def _thinking_level_for_model(model: str) -> str:
    low = model.lower()
    if "helium" in low or "flash-lite" in low:
        return "minimal"
    if "hydrogen" in low or "neon" in low or "carbon" in low or "argon" in low:
        return "low"
    return "minimal"


class VisualGrounder:
    """Bound the wait for an uncertain icon. Avoid parallel uploads and extra fallback models."""

    def __init__(
        self, api_key: str, model: str = "gemini-3.5-flash-lite", timeout_s: float = 4.5
    ):
        self._client = genai.Client(
            api_key=api_key, http_options={"timeout": int(timeout_s * 1000)}
        )
        self.model = model
        self.timeout_s = timeout_s

    async def close(self):
        await self._client.aio.aclose()
        self._client.close()

    async def _call_model(self, model, b64, prompt):
        interaction = await self._client.aio.interactions.create(
            model=model,
            input=[
                {"type": "image", "mime_type": "image/jpeg", "data": b64},
                {"type": "text", "text": prompt},
            ],
            generation_config={"thinking_level": _thinking_level_for_model(model)},
            response_format={
                "type": "text",
                "mime_type": "application/json",
                "schema": VisualTargetMatch.model_json_schema(),
            },
            store=False,
        )
        raw = (interaction.output_text or "").strip()
        if not raw:
            return VisualTargetMatch(
                found=False, reason=f"{model} returned an empty response."
            )
        return VisualTargetMatch.model_validate_json(raw)

    async def locate(self, shot: Shot, target_description: str) -> VisualTargetMatch:
        b64 = await asyncio.to_thread(_grounding_jpeg, shot)
        prompt = (
            f"Locate the exact clickable UI element described as: {target_description!r}.\n"
            f"Original screen size: {shot.width}x{shot.height}.\n"
            "Return normalized integer coordinates in 0..1000 where (0,0) is top-left and (1000,1000) is bottom-right. "
            "Place (x_norm, y_norm) dead-center on the clickable target. If not visible, set found=false."
        )

        try:
            async with asyncio.timeout(self.timeout_s):
                return await self._call_model(self.model, b64, prompt)
        except TimeoutError:
            return VisualTargetMatch(
                found=False, reason="No reliable location in time. Recheck the screen."
            )
