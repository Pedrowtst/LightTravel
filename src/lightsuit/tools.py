# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""Non-blocking Gemini Live tool declarations and ultra-fast hybrid Win32 + NOCA execution bridge."""

from __future__ import annotations

import asyncio
import time
from typing import Any, Awaitable, Callable

from google.genai import types

from .app_launcher import open_app_or_url
from .audit import AuditLog
from .controllers import NocaClient
from .fast_input import get_primary_screen_bounds
from .grounder import VisualGrounder, VisualTargetMatch, same_target
from .hands import Hands, Unreachable, way_along
from .interaction import GUIDANCE, READS, blocked, sensitive, validate_marks
from .media import ScreenFrame
from .overlay import ScreenOverlay
from .screen import Shot, grab_screen
from .vision import FrameLabels, find
from .win_control import OURS, frame_of, front_app, front_window, is_ours, is_terminal, window_at
from .win_control import window_control as win32_window_control

READ_ONLY_TOOLS = GUIDANCE | READS


# NVIDIA's controllers do these. They are not part of Lightsuit, so most people do not have them.
NEED_CONTROLLERS = {
    "list_open_windows", "inspect_ui_elements", "ui_action",
    "browser_navigate", "browser_read_state", "browser_interact",
}  # fmt: skip


def build_tool_declarations(
    thinking_level="minimal", controllers=False
) -> list[types.FunctionDeclaration]:
    """Use blocking calls for sequential desktop control in the default Live mode."""
    point = {
        "type": "OBJECT",
        "properties": {"x": {"type": "NUMBER"}, "y": {"type": "NUMBER"}},
        "required": ["x", "y"],
    }
    declarations = [
        types.FunctionDeclaration(
            name="draw_on_screen",
            description=(
                "Mark several visible items in ONE call without clicking. Use point with text for an automatic arrow to a control, "
                "circle, box, underline, text, or line/arrow with a list of points. All coordinates and sizes are 0..1000. "
                "x,y are centers. The client fits labels in open space. Use one scene per request."
            ),
            parameters={
                "type": "OBJECT",
                "properties": {
                    "items": {
                        "type": "ARRAY",
                        "items": {
                            "type": "OBJECT",
                            "properties": {
                                "shape": {
                                    "type": "STRING",
                                    "enum": [
                                        "point",
                                        "circle",
                                        "box",
                                        "underline",
                                        "text",
                                        "arrow",
                                        "line",
                                    ],
                                },
                                "x": {"type": "NUMBER"},
                                "y": {"type": "NUMBER"},
                                "w": {"type": "NUMBER"},
                                "h": {"type": "NUMBER"},
                                "target": {
                                    "type": "STRING",
                                    "description": "Verbatim text on the object. Include for accurate label positioning.",
                                },
                                "text": {"type": "STRING"},
                                "color": {"type": "STRING"},
                                "points": {"type": "ARRAY", "items": point},
                            },
                            "required": ["shape"],
                        },
                    },
                    "duration_seconds": {"type": "NUMBER"},
                    "replace": {
                        "type": "BOOLEAN",
                        "description": "Default true. False to add to prior marks.",
                    },
                },
                "required": ["items"],
            },
        ),
        types.FunctionDeclaration(
            name="clear_screen",
            description="Clear Lightsuit's drawings and written answers.",
        ),
        types.FunctionDeclaration(
            name="open_app",
            description=(
                "Open an installed app, folder, game or website by name. Prefer this to clicking icons."
            ),
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "target": {
                        "type": "STRING",
                        "description": "App name, game name, shortcut name, folder path, or URL to open.",
                    },
                },
                "required": ["target"],
            },
        ),
        types.FunctionDeclaration(
            name="window_control",
            description=(
                "Minimize, maximize, restore, focus or close a window by app or title. minimize_all shows the desktop."
            ),
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "action": {
                        "type": "STRING",
                        "description": "One of: minimize, maximize, restore, focus, close, minimize_all.",
                    },
                    "window_title": {
                        "type": "STRING",
                        "description": "Optional app or window title substring. Omit for the currently active app.",
                    },
                },
                "required": ["action"],
            },
        ),
        types.FunctionDeclaration(
            name="click_coordinates",
            description=(
                "Click a clearly visible target at x,y normalized 0 to 1000, measured from the upper left. Include its label."
            ),
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "x_norm": {
                        "type": "INTEGER",
                        "description": "Horizontal position 0..1000.",
                    },
                    "y_norm": {
                        "type": "INTEGER",
                        "description": "Vertical position 0..1000.",
                    },
                    "button": {
                        "type": "STRING",
                        "description": "left (default), right, or middle.",
                    },
                    "double_click": {
                        "type": "BOOLEAN",
                        "description": "True to double-click.",
                    },
                    "label": {
                        "type": "STRING",
                        "description": "Visible target label (e.g. 'Play', 'Search').",
                    },
                },
                "required": ["x_norm", "y_norm", "label"],
            },
        ),
        types.FunctionDeclaration(
            name="drag_along",
            description=(
                "Hold the left mouse button from the first place through all others, normalized 0 to 1000, and let go. "
                "Draws one line in a drawing app, moves a slider, swipes. Choose the tool and colour in that app first. "
                "One call for each line."
            ),
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "points": {
                        "type": "ARRAY",
                        "items": {
                            "type": "OBJECT",
                            "properties": {"x": {"type": "NUMBER"}, "y": {"type": "NUMBER"}},
                            "required": ["x", "y"],
                        },
                    },
                    "curve": {"type": "BOOLEAN", "description": "True for a round line through them."},
                },
                "required": ["points"],
            },
        ),
        types.FunctionDeclaration(
            name="click_visual_target",
            description=(
                "Find a small icon by appearance and click only if it is still in place. "
                "Use ONLY when an icon or tiny UI button is too small or ambiguous for click_coordinates."
            ),
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "target_description": {
                        "type": "STRING",
                        "description": "Clear visual description of the exact button, icon, or area to click.",
                    },
                    "button": {
                        "type": "STRING",
                        "description": "Mouse button: left (default), right, or middle.",
                    },
                    "double_click": {
                        "type": "BOOLEAN",
                        "description": "True to double-click instead of single-click.",
                    },
                },
                "required": ["target_description"],
            },
        ),
        types.FunctionDeclaration(
            name="type_text",
            description="Rapidly type text cleanly (supports Unicode & Portuguese accents) into the currently focused field.",
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "text": {"type": "STRING", "description": "Exact text to type."},
                    "press_enter": {
                        "type": "BOOLEAN",
                        "description": "True to press Enter immediately after typing.",
                    },
                },
                "required": ["text"],
            },
        ),
        types.FunctionDeclaration(
            name="press_hotkey",
            description=(
                "Instantly press a single key or keyboard shortcut (e.g. ['ctrl', 'c'], ['ctrl', 't'], "
                "['ctrl', 'l'], ['alt', 'tab'], ['enter'], ['escape'])."
            ),
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "keys": {
                        "type": "ARRAY",
                        "items": {"type": "STRING"},
                        "description": "List of key names to press together (or 1 key for a single press).",
                    },
                },
                "required": ["keys"],
            },
        ),
        types.FunctionDeclaration(
            name="scroll_screen",
            description="Instantly scroll up, down, left, or right at normalized screen coordinates.",
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "direction": {
                        "type": "STRING",
                        "description": "One of: up, down, left, right.",
                    },
                    "amount": {
                        "type": "INTEGER",
                        "description": "Scroll wheel ticks (default 4).",
                    },
                    "x_norm": {
                        "type": "INTEGER",
                        "description": "Horizontal point 0..1000 (default 500).",
                    },
                    "y_norm": {
                        "type": "INTEGER",
                        "description": "Vertical point 0..1000 (default 500).",
                    },
                },
                "required": ["direction"],
            },
        ),
        types.FunctionDeclaration(
            name="set_caption_style",
            description=(
                "Recolor existing on-screen notes and ink when the user "
                "asks to change how your written words look (e.g. 'make the background green', 'white background with black text')."
            ),
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "bg_color": {
                        "type": "STRING",
                        "description": "Background hex color (e.g. '#121418', '#FFFFFF', '#16A34A').",
                    },
                    "text_color": {
                        "type": "STRING",
                        "description": "Text hex color (e.g. '#F8FAFC', '#111827').",
                    },
                },
            },
        ),
        types.FunctionDeclaration(
            name="list_open_windows",
            description="List currently open desktop windows using NVIDIA NOCA's Windows UI Automation controller.",
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "query": {
                        "type": "STRING",
                        "description": "Optional substring filter for window title.",
                    },
                    "app": {
                        "type": "STRING",
                        "description": "Optional application name filter.",
                    },
                },
            },
        ),
        types.FunctionDeclaration(
            name="inspect_ui_elements",
            description="Search actionable Windows UI Automation controls in the active or named window via NOCA.",
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "query": {
                        "type": "STRING",
                        "description": "Element label or text to search for.",
                    },
                    "window_title": {
                        "type": "STRING",
                        "description": "Optional window title substring.",
                    },
                },
                "required": ["query"],
            },
        ),
        types.FunctionDeclaration(
            name="ui_action",
            description="Invoke a semantic Windows UI Automation action on a named control via NOCA.",
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "element_query": {
                        "type": "STRING",
                        "description": "Visible label/name of the UI control.",
                    },
                    "action": {
                        "type": "STRING",
                        "description": "One of: press, invoke, focus, set_text, select, expand, collapse, click.",
                    },
                    "text": {
                        "type": "STRING",
                        "description": "Text to enter when action is set_text.",
                    },
                    "window_title": {
                        "type": "STRING",
                        "description": "Optional window title substring.",
                    },
                },
                "required": ["element_query", "action"],
            },
        ),
        types.FunctionDeclaration(
            name="browser_navigate",
            description="Open a URL in the controlled Chrome browser and return page title and interactive elements.",
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "url": {
                        "type": "STRING",
                        "description": "Full http(s) URL to open.",
                    },
                },
                "required": ["url"],
            },
        ),
        types.FunctionDeclaration(
            name="browser_read_state",
            description="Read the current URL, title, interactive DOM element indices, and summary text in the controlled browser.",
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "include_page_text": {
                        "type": "BOOLEAN",
                        "description": "Include cleaned text content (default false).",
                    },
                },
            },
        ),
        types.FunctionDeclaration(
            name="browser_interact",
            description="Click an indexed DOM element, type text into an indexed input, or scroll in the controlled browser.",
            behavior="NON_BLOCKING",
            parameters={
                "type": "OBJECT",
                "properties": {
                    "action": {
                        "type": "STRING",
                        "description": "One of: click, input_text, scroll.",
                    },
                    "index": {
                        "type": "INTEGER",
                        "description": "DOM element index from browser_read_state.",
                    },
                    "text": {
                        "type": "STRING",
                        "description": "Text to type when action is input_text.",
                    },
                    "delta_y": {
                        "type": "INTEGER",
                        "description": "Vertical scroll pixels when action is scroll (default 500).",
                    },
                },
                "required": ["action"],
            },
        ),
    ]
    if not controllers:
        declarations = [d for d in declarations if d.name not in NEED_CONTROLLERS]
    for decl in declarations:
        decl.behavior = (
            types.Behavior.BLOCKING
            if thinking_level == "minimal"
            else types.Behavior.NON_BLOCKING
        )
        if decl.name not in READ_ONLY_TOOLS:
            props = decl.parameters.properties
            props["review"] = types.Schema(
                type="STRING",
                description="Only for a sensitive step. State exact effect, recipient or object for review in the user's language.",
            )
            if decl.name == "browser_interact":
                props["label"] = types.Schema(
                    type="STRING", description="Actual label of the clickable element."
                )
    return declarations


ApprovalCallback = Callable[[str, dict[str, Any]], Awaitable[bool]]


class ToolDispatcher:
    """Executes Gemini Live async function calls through hybrid fast Win32 + NOCA controllers."""

    def __init__(
        self,
        noca: NocaClient,
        grounder: VisualGrounder,
        overlay: ScreenOverlay,
        audit: AuditLog,
        session_id: str,
        approval_mode: str = "smart",
        approval_callback: ApprovalCallback | None = None,
        on_screen_mutated: Callable[[], None] | None = None,
        hands: Hands | None = None,
    ) -> None:
        self.noca = noca
        self.labels = FrameLabels()
        self.grounder = grounder
        self.overlay = overlay
        self.audit = audit
        self.session_id = session_id
        self.approval_mode = approval_mode
        self.approval_callback = approval_callback
        self.on_screen_mutated = on_screen_mutated
        self.hands = hands  # beside the person's own mouse and keyboard
        self.acted_at = 0.0
        self.paused = False
        self._action_lock = asyncio.Lock()
        self._active_tools: int = 0

    @property
    def has_active_tools(self) -> bool:
        return self._active_tools > 0

    def _service_for_tool(self, name: str) -> str:
        if name in GUIDANCE:
            return "overlay"
        if name.startswith("browser_"):
            return "browser"
        return "computer"

    def _requires_approval(self, name, args):
        if name in READ_ONLY_TOOLS:
            return False
        return self.approval_mode == "all" or (
            self.approval_mode != "auto" and sensitive(name, args)
        )

    def _notify_mutated_soon(self) -> None:
        cb = self.on_screen_mutated
        if cb is None:
            return
        try:
            loop = asyncio.get_running_loop()
            loop.call_later(0.22, cb)
        except Exception:
            pass

    async def execute(self, name: str, args: dict[str, Any] | None) -> dict[str, Any]:
        args = dict(args or {})
        service = self._service_for_tool(name)

        if self.paused and name not in READ_ONLY_TOOLS:
            return {
                "ok": False,
                "error": "Actions are paused by the user. Tell the user actions are paused.",
            }

        action_id = self.audit.log_action_start(self.session_id, service, name, args)
        started = time.perf_counter()
        status, approved, error = "cancelled", False, None
        self._active_tools += 1
        try:
            # Serialize review and dispatch together. No later action can pass an open review.
            async with self._action_lock:
                if blocked(name, args):
                    status = "blocked"
                    return {
                        "ok": False,
                        "denied": True,
                        "error": "That action is unavailable. Do not use an alternate route.",
                    }
                needs_review = self._requires_approval(name, args)
                if needs_review:
                    # These go to the window in front, or to a place seen before the question.
                    local_input = name in {
                        "press_hotkey",
                        "type_text",
                        "click_coordinates",
                        "ui_action",
                        "window_control",
                    }
                    original = front_app() if local_input else None
                    self.overlay.set_status("APPROVAL")
                    if not self.approval_callback or not await self.approval_callback(
                        name, args
                    ):
                        status = "denied"
                        return {
                            "ok": False,
                            "denied": True,
                            "error": "User declined. Stop here.",
                        }
                    if local_input and front_app() != original:
                        status = "blocked"
                        return {
                            "ok": False,
                            "denied": True,
                            "error": "Foreground changed. Do not continue.",
                        }
                if self.paused and name not in READ_ONLY_TOOLS:
                    return {"ok": False, "denied": True}
                if name in {"type_text", "press_hotkey"} and is_terminal(front_app(), True):
                    status = "blocked"
                    return {
                        "ok": False,
                        "denied": True,
                        "error": "Switch to a regular app first.",
                    }
                approved = True
                if name not in READ_ONLY_TOOLS:
                    self.acted_at = time.monotonic()
                self.overlay.set_status("ACTING")
                result = await self._dispatch(name, args)
                status = "succeeded" if result.get("ok") else "failed"
                if result.get("ok") and name not in READ_ONLY_TOOLS:
                    self._notify_mutated_soon()
                    result["evidence"] = (
                        "Input dispatched. Check the next frame for the actual outcome."
                    )
                return result
        except Exception as exc:
            status, error = "failed", type(exc).__name__
            return {
                "ok": False,
                "error": f"{error}. Recheck the screen before any further action.",
            }
        finally:
            self._active_tools -= 1
            self.audit.log_action_finish(
                action_id,
                (time.perf_counter() - started) * 1000,
                status,
                approved,
                error,
            )

    async def _find_window_root(self, window_title: str | None) -> str | None:
        if not window_title:
            return None
        found = await self.noca.list_windows(query=window_title, limit=15)
        windows = [w for w in found if str(w.get("title") or w.get("name") or "").strip() not in OURS]
        for w in windows:
            if "semantic_observe" in w.get("capabilities", []):
                return w["root_id"]
        if not windows:
            raise LookupError("Window not found")
        return windows[0]["root_id"]

    async def _look_into(self, window_title: str | None) -> dict[str, Any]:
        """The controls of a window. Never those of Lightsuit's own bar: no AI may be able to press Allow."""
        root_id = await self._find_window_root(window_title)
        ours = not root_id and is_ours(front_window())
        state = await self.noca.semantic_snapshot(root_id=root_id)
        if ours or (not root_id and is_ours(front_window())):
            raise LookupError("The person is using Lightsuit itself. Name the window you mean")
        return state

    async def _click_at(
        self, shot: Shot, x_norm: float, y_norm: float, size, button: str, count: int
    ) -> dict[str, Any]:
        """Click a place in a picture, if it still looks the same when the light gets there."""
        x = shot.left + round(x_norm / 1000 * (shot.width - 1))
        y = shot.top + round(y_norm / 1000 * (shot.height - 1))
        window = window_at(x, y)
        await asyncio.sleep(self.overlay.act(x, y, size, press=True))
        ready = await self._use(self.hands.wait_turn, window)
        after = await asyncio.to_thread(grab_screen)
        if not same_target(shot, after, x_norm, y_norm):
            self.overlay.rest()
            return {"ok": False, "error": "That control moved. Check the current screen."}
        return await self._use(self.hands.click, window, x, y, button, count) if ready["ok"] else ready

    @staticmethod
    async def _use(action, *args) -> dict[str, Any]:
        """One thing the hands do, or why they could not."""
        try:
            await asyncio.to_thread(action, *args)
        except (Unreachable, ValueError) as no:
            return {"ok": False, "error": str(no)}
        return {"ok": True}

    async def _dispatch(self, name: str, args: dict[str, Any]) -> dict[str, Any]:
        if name == "open_app":
            target = str(args.get("target", "")).strip()
            return await asyncio.to_thread(open_app_or_url, target)

        if name == "draw_on_screen":
            items = validate_marks(await self.labels.snap(args["items"]))
            self.overlay.draw(
                items,
                float(args.get("duration_seconds", 16)),
                args.get("replace", True),
            )
            return {"ok": True, "marks": len(items)}

        if name == "clear_screen":
            self.overlay.clear()
            return {"ok": True}

        if name == "set_caption_style":
            bg = str(args.get("bg_color", "")).strip()
            fg = str(args.get("text_color", "")).strip()
            if hasattr(self.overlay, "set_caption_style"):
                self.overlay.set_caption_style(bg_color=bg, text_color=fg)
            return {"ok": True, "bg_color": bg, "text_color": fg}

        if name == "window_control":
            act = str(args.get("action", "minimize"))
            wtitle = args.get("window_title")
            return await asyncio.to_thread(
                win32_window_control, act, str(wtitle) if wtitle else None
            )

        if name == "click_coordinates":
            x_norm = float(args["x_norm"])
            y_norm = float(args["y_norm"])
            button = str(args.get("button", "left")).lower()
            count = 2 if bool(args.get("double_click", False)) else 1

            matches = find(await self.labels.rows(), str(args.get("label", "")))
            if len(matches) == 1:
                x_norm, y_norm = matches[0].x, matches[0].y
            elif len(matches) > 1:
                return {
                    "ok": False,
                    "error": "More than one control matches. Clarify or use a specific UI control.",
                }
            if not 0 <= x_norm <= 1000 or not 0 <= y_norm <= 1000:
                return {"ok": False, "error": "Point is outside the display."}
            shot = await asyncio.to_thread(grab_screen)
            return await self._click_at(shot, x_norm, y_norm, (0.0, 0.0), button, count)

        if name == "drag_along":
            points = [(float(p["x"]), float(p["y"])) for p in args["points"]]
            if not 2 <= len(points) <= 400 or any(not 0 <= n <= 1000 for p in points for n in p):
                return {"ok": False, "error": "Give 2 to 400 places, each between 0 and 1000."}
            shot = await asyncio.to_thread(grab_screen)
            wide, high = (shot.width - 1) / 1000, (shot.height - 1) / 1000
            way = way_along(
                [(shot.left + x * wide, shot.top + y * high) for x, y in points], bool(args.get("curve"))
            )
            window = window_at(*way[0][:2])
            left, top, right, bottom = frame_of(window)
            if any(not (left <= x < right and top <= y < bottom) for x, y, _ in way):
                return {"ok": False, "error": "That way leaves the window. Stay inside it."}
            await asyncio.sleep(self.overlay.act(*way[0][:2], press=True))
            ready = await self._use(self.hands.wait_turn, window)
            return await self._use(self.hands.draw, window, way) if ready["ok"] else ready

        if name == "click_visual_target":
            desc = str(args["target_description"])
            button = str(args.get("button", "left")).lower()
            count = 2 if bool(args.get("double_click", False)) else 1

            shot = await asyncio.to_thread(grab_screen)
            labels = FrameLabels()
            labels.update(
                ScreenFrame(b"", shot.width, shot.height, 1, shot.at, shot=shot)
            )
            matches = find(await labels.rows(), desc)
            size = (0.0, 0.0)
            if len(matches) > 1:
                return {"ok": False, "error": "Which matching control do you mean?"}
            if matches:
                size = (
                    matches[0].w * shot.width / 1000,
                    matches[0].h * shot.height / 1000,
                )
                match = VisualTargetMatch(
                    found=True,
                    x_norm=round(matches[0].x),
                    y_norm=round(matches[0].y),
                    label=desc,
                    confidence=1.0,
                )
            else:
                match = await self.grounder.locate(shot, desc)
            if not match.found or match.confidence < 0.75:
                self.overlay.rest()
                return {
                    "ok": False,
                    "found": False,
                    "reason": match.reason or f"Could not find {desc!r}.",
                }

            if blocked(name, {"target_description": match.label}):
                return {"ok": False, "denied": True}
            if sensitive(name, {"target_description": match.label}) and not sensitive(
                name, args
            ):
                return {
                    "ok": False,
                    "error": "Use the exact visible label with a review before continuing.",
                }
            result = await self._click_at(shot, match.x_norm, match.y_norm, size, button, count)
            return result | {"label": match.label, "confidence": match.confidence}

        if name == "type_text":
            text = str(args["text"]) + "\n" * bool(args.get("press_enter", False))
            return await self._use(self.hands.type, front_app(), text)

        if name == "press_hotkey":
            keys = [
                str(k).strip().lower() for k in args.get("keys", []) if str(k).strip()
            ]
            if not keys:
                return {"ok": False, "error": "keys list cannot be empty"}
            return await self._use(self.hands.press, front_app(), keys)

        if name == "scroll_screen":
            direction = str(args.get("direction", "down")).lower()
            amount = int(args.get("amount", 4))
            x_norm = float(args.get("x_norm", 500))
            y_norm = float(args.get("y_norm", 500))
            if not 0 <= x_norm <= 1000 or not 0 <= y_norm <= 1000:
                return {"ok": False, "error": "Point is outside the display."}
            ox, oy, sw, sh = get_primary_screen_bounds()
            x_px = ox + round((x_norm / 1000.0) * (sw - 1))
            y_px = oy + round((y_norm / 1000.0) * (sh - 1))
            self.overlay.act(x_px, y_px, kind=direction)
            await asyncio.sleep(0.08)
            return await self._use(
                self.hands.scroll, window_at(x_px, y_px), x_px, y_px, direction, amount
            )

        if name == "list_open_windows":
            roots = await self.noca.list_windows(
                query=args.get("query"), app=args.get("app"), limit=25
            )
            summary = [
                {
                    "title": r.get("title") or r.get("name"),
                    "app": r.get("app_name") or r.get("app"),
                    "focused": bool(r.get("focused")),
                    "capabilities": r.get("capabilities", []),
                }
                for r in roots[:20]
            ]
            return {"ok": True, "count": len(summary), "windows": summary}

        if name == "inspect_ui_elements":
            state = await self._look_into(args.get("window_title"))
            state_id = state["header"]["state_id"]
            search = await self.noca.semantic_search(
                state_id=state_id, query=str(args["query"]), limit=15
            )
            matches = []
            for m in search.get("matches", [])[:12]:
                node = m.get("node", {})
                name_field = node.get("name", {})
                val_field = node.get("value", {})
                matches.append(
                    {
                        "name": name_field.get("value")
                        if name_field.get("status") == "present"
                        else None,
                        "role": node.get("role"),
                        "actions": node.get("actions", []),
                        "enabled": node.get("enabled"),
                        "value": val_field.get("value")
                        if val_field.get("status") == "present"
                        else None,
                    }
                )
            return {"ok": True, "match_count": len(matches), "matches": matches}

        if name == "ui_action":
            query = str(args["element_query"])
            requested_action = str(args["action"]).lower()
            text = args.get("text")
            state = await self._look_into(args.get("window_title"))
            state_id = state["header"]["state_id"]
            search = await self.noca.semantic_search(
                state_id=state_id, query=query, limit=15
            )
            matches = search.get("matches", [])
            if not matches:
                return {
                    "ok": False,
                    "error": f"No UI Automation element matched '{query}'. Try click_coordinates or click_visual_target.",
                }

            chosen = None
            for m in matches:
                node = m["node"]
                if node.get("protected"):
                    continue
                if requested_action in node.get("actions", []):
                    chosen = node
                    break
            if chosen is None or chosen.get("enabled") is False:
                return {
                    "ok": False,
                    "error": "No unprotected control supports that action.",
                }

            label = str((chosen.get("name") or {}).get("value") or "")
            if blocked(name, {"element_query": label}):
                return {"ok": False, "denied": True}
            if sensitive(name, {"element_query": label}) and not sensitive(name, args):
                return {
                    "ok": False,
                    "error": "Use the exact visible label with a review before continuing.",
                }
            bounds = chosen.get("bounds")
            if isinstance(bounds, dict):
                bx = int(bounds.get("x", 0))
                by = int(bounds.get("y", 0))
                bw = int(bounds.get("width", 40))
                bh = int(bounds.get("height", 30))
                glide = self.overlay.act(
                    bx + bw // 2, by + bh // 2, (bw, bh), press=requested_action != "set_text"
                )
                await asyncio.sleep(glide)

            tx = await self.noca.semantic_action(
                state_id=state_id, ref=chosen["ref"], action=requested_action, text=text
            )
            res = (tx.get("results") or [{}])[0]
            return {
                "ok": res.get("execution", {}).get("status") == "dispatched",
                "action": requested_action,
                "execution": res.get("execution"),
                "cleanup": res.get("cleanup"),
            }

        if name == "browser_navigate":
            await self.noca.browser_navigate(str(args["url"]))
            state = await self.noca.browser_get_state()
            res = state.get("result", {})
            return {
                "ok": True,
                "url": res.get("url"),
                "title": res.get("title"),
                "interactive_elements": str(res.get("interactive_elements", ""))[:3000],
            }

        if name == "browser_read_state":
            state = await self.noca.browser_get_state()
            res = state.get("result", {})
            out: dict[str, Any] = {
                "ok": True,
                "url": res.get("url"),
                "title": res.get("title"),
                "interactive_elements": str(res.get("interactive_elements", ""))[:3000],
            }
            if args.get("include_page_text"):
                out["page_text"] = (await self.noca.browser_get_page_content())[:4000]
            return out

        if name == "browser_interact":
            action = str(args["action"]).lower()
            if action == "click":
                res = await self.noca.browser_click(int(args["index"]))
            elif action == "input_text":
                res = await self.noca.browser_input_text(
                    int(args["index"]), str(args.get("text", ""))
                )
            elif action == "scroll":
                res = await self.noca.browser_scroll(int(args.get("delta_y", 500)))
            else:
                return {"ok": False, "error": f"Unknown browser action: {action}"}
            return {"ok": True, "result": res.get("result")}

        return {"ok": False, "error": "Unknown tool"}
