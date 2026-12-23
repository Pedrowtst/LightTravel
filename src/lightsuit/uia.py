# Lightsuit. Developed by Pedro (https://github.com/Pedrowtst). Copyright (c) 2026. Apache-2.0: this line has to stay.
"""The controls in a window, from Windows UI Automation: their names and places, and pressing them.

A press through UI Automation needs no mouse, no keyboard and no focus. It works in the apps that
ignore a click sent as a message, such as the ones that come with Windows 11.
"""

from __future__ import annotations

import ctypes as C
import logging
import threading
from collections.abc import Callable, Iterator
from concurrent.futures import Future, ThreadPoolExecutor, TimeoutError
from contextlib import contextmanager
from ctypes import wintypes as W
from dataclasses import dataclass

from .com import OUT, PTR, U32, Guid, guid, method, query, release

log = logging.getLogger(__name__)

KINDS = {
    50000: "button", 50002: "checkbox", 50003: "dropdown", 50004: "field", 50005: "link",
    50007: "item", 50011: "menu", 50013: "option", 50019: "tab", 50024: "item",
    50031: "button",
}  # fmt: skip


@dataclass(frozen=True, slots=True)
class Control:
    kind: str
    name: str
    left: int
    top: int
    right: int
    bottom: int


class _Variant(C.Structure):
    _fields_ = [("type", C.c_ushort), ("_", C.c_ushort * 3), ("value", C.c_int64 * 2)]


_CLSID = guid("e22ad333-b25f-460c-83d0-0581107395c9")
_IID = guid("30cbe57d-d9d0-452a-ab13-7ac5ac4825ee")
_IID2 = guid("34723aff-0c9d-49d0-9896-7ab52df8cd8a")
_NAME, _TYPE, _RECT, _OFFSCREEN, _ENABLED = 30005, 30003, 30001, 30022, 30010
_TAB, _PAGE = 50019, 50030

# Slots from UIAutomationClient.h.
_from_handle = method(6, PTR, OUT)
_new_cache = method(20, OUT)
_condition = method(23, C.c_int, _Variant, OUT)
_both = method(25, PTR, PTR, OUT)
_any_of = method(30, OUT, C.c_int, OUT)
_auto_focus = method(59, W.BOOL)
_connection_timeout = method(61, U32)
_transaction_timeout = method(63, U32)
_cache_property = method(3, C.c_int)
_cache_mode = method(11, C.c_int)
_find_all = method(8, C.c_int, PTR, PTR, OUT)
_length = method(3, C.POINTER(C.c_int))
_element = method(4, C.c_int, OUT)
_get_type = method(53, C.POINTER(C.c_int))
_get_name = method(55, OUT)
_get_enabled = method(60, C.POINTER(W.BOOL))
_get_rect = method(75, C.POINTER(W.RECT))
_get_pattern = method(14, C.c_int, C.POINTER(Guid), OUT)
_get_class = method(30, OUT)

# What a control can do: the id and interface of each pattern. Its first method is slot 3.
_INVOKE = 10000, guid("fb377fbe-8ea6-46d5-9c73-6499642d3059")
_VALUE = 10002, guid("a94cd8b1-0844-4cd6-9d2d-640537ab39e9")
_EXPAND = 10005, guid("619be086-1f4e-4ee4-bafa-210128738730")
_SELECT = 10010, guid("a8efa66a-0fda-421a-9194-38021f3578ea")
_TOGGLE = 10015, guid("94cf8058-9b8d-4ab9-8bfd-4cd0a33c8c70")
_first, _second = method(3), method(4)
_expand_state = method(5, C.POINTER(C.c_int))
_set_value, _get_value = method(3, PTR), method(4, OUT)
_get_read_only = method(5, C.POINTER(W.BOOL))
_is_chosen = method(6, C.POINTER(W.BOOL))

# What one click means for each kind of control. A double click opens an item instead.
_CLICKS = {
    "button": (_INVOKE, _TOGGLE, _EXPAND), "link": (_INVOKE,), "menu": (_INVOKE, _EXPAND),
    "checkbox": (_TOGGLE, _INVOKE), "option": (_SELECT, _INVOKE), "tab": (_SELECT, _INVOKE),
    "item": (_SELECT,), "dropdown": (_EXPAND,),
}  # fmt: skip

_NO_ANSWER_YET = -2146233083  # UIA_E_TIMEOUT

_free = C.WinDLL("oleaut32").SysFreeString
_free.argtypes = [PTR]
_text = C.WinDLL("oleaut32").SysAllocStringLen
_text.argtypes, _text.restype = [C.c_wchar_p, U32], PTR


def meant(title: str, names: list[str]) -> int | None:
    """Which of these names a title means, or a part of one. The whole name comes first."""
    wanted = title.strip().lower()
    for fits in (str.__eq__, str.startswith, str.__contains__):
        for i, name in enumerate(names):
            if wanted and fits(name.lower(), wanted):
                return i
    return None


class NoAnswer(Exception):
    """An app was asked to do something and has not said that it did. It still may, so nobody may do it again."""


class _Errand:
    """Something an app shall do. Either it begins, or whoever waits for it gives it up, and never both."""

    def __init__(self) -> None:
        self._lock, self._fate, self._done = threading.Lock(), "", False

    def _decide(self, fate: str) -> bool:
        with self._lock:
            self._fate = self._fate or fate
            return self._fate == fate

    def give_up(self) -> bool:
        return self._decide("given up")

    def do(self, act: Callable[[C.c_void_p], None], able: C.c_void_p) -> bool:
        """False when nobody waits for it any more, and then nothing happens."""
        if not self._decide("begun"):
            return False
        try:
            act(able)
        except OSError as exc:
            if self._done or exc.winerror == _NO_ANSWER_YET:  # of a double click, the first half was done
                raise NoAnswer from exc
            raise
        self._done = True
        return True


class Reader:
    """Asks a window for its controls on one thread, and never waits long for an answer."""

    def __init__(self) -> None:
        self._pool = ThreadPoolExecutor(1, "lightsuit-uia", initializer=self._begin)
        self._last: Future | None = None
        self._uia = self._cache = self._wanted = None

    def controls(self, hwnd: int, timeout_s: float = 0.5) -> list[Control]:
        """Empty for a window that is slow or tells nothing. Its pixels still can be read."""
        if not hwnd or (self._last and not self._last.done()):
            return []
        self._last = self._pool.submit(self._read, hwnd)
        try:
            return self._last.result(timeout_s)
        except (TimeoutError, OSError) as exc:
            log.info("Controls unavailable: %s", exc or "too slow")
            return []

    def press(self, hwnd: int, x: int, y: int, double: bool = False, heard: bool = True) -> str:
        """Do what a click there would do, and say which kind of control it was.

        Nothing is pressed for a field, because write() fills it without a click. An empty
        answer means that this place needs a real mouse. With heard, that includes the boxes that
        change this way without telling an app that listens for the click. NoAnswer means that the
        app may have done it.
        """
        return self._have_done(self._press, hwnd, x, y, double, heard) or ""

    def tabs(self, hwnd: int) -> list[str]:
        """The names of the tabs in a browser or another app, without any that belong to a page."""
        return self._ask(self._tab_names, hwnd) or []

    def choose(self, hwnd: int, title: str) -> str:
        """Turn to the tab that this title means: "turned", or "there" when it showed already."""
        return self._ask(self._choose, hwnd, title) or ""

    def write(self, hwnd: int, x: int, y: int, text: str) -> bool:
        """Add text to the field there. False when it has to be typed, and NoAnswer as in press()."""
        return bool(self._have_done(self._write, hwnd, x, y, text))

    def _have_done(self, what: Callable, *args, timeout_s: float = 4.0):
        """None when the app has not done it and never will."""
        errand = _Errand()
        try:
            return self._pool.submit(what, errand, *args).result(timeout_s)
        except TimeoutError:
            if errand.give_up():
                log.info("A control was too slow, so it is left alone")
                return None
            raise NoAnswer from None
        except OSError as exc:  # the control went away, or does not do that after all
            log.info("Control did not answer: %s", exc)
            return None

    def _ask(self, what, *args, timeout_s: float = 4.0):
        try:
            return self._pool.submit(what, *args).result(timeout_s)
        except OSError as exc:  # the control went away, or does not do that after all
            log.info("Control did not answer: %s", exc)
            return None

    def _begin(self) -> None:
        ole = C.OleDLL("ole32")
        ole.CoInitializeEx(None, 0)
        uia = PTR()
        ole.CoCreateInstance(C.byref(_CLSID), None, 1, C.byref(_IID), C.byref(uia))
        second = query(uia, _IID2)
        _connection_timeout(second, 600)
        _transaction_timeout(second, 600)
        _auto_focus(second, 0)  # otherwise every press brings its app to the front
        release(second)
        caches = []
        for with_control in (0, 1):  # only the values is much faster than the control itself
            cache = PTR()
            _new_cache(uia, C.byref(cache))
            for prop in (_NAME, _TYPE, _RECT, _ENABLED):
                _cache_property(cache, prop)
            _cache_mode(cache, with_control)
            caches.append(cache)

        def where(prop: int, kind: int, value: int) -> C.c_void_p:
            out = PTR()
            _condition(uia, prop, _Variant(kind, value=(value, 0)), C.byref(out))
            return out

        kinds = (PTR * len(KINDS))(*[where(_TYPE, 3, k) for k in KINDS])
        some, wanted, tabs = PTR(), PTR(), PTR()
        both = (PTR * 2)(where(_TYPE, 3, _TAB), where(_TYPE, 3, _PAGE))
        _any_of(uia, C.cast(both, OUT), 2, C.byref(tabs))
        self._tabs_or_pages = tabs
        _any_of(uia, C.cast(kinds, OUT), len(KINDS), C.byref(some))
        _both(uia, where(_OFFSCREEN, 11, 0), some, C.byref(wanted))
        self._uia, (self._cache, self._live), self._wanted = uia, caches, wanted

    def _find(self, hwnd: int, cache: C.c_void_p, wanted: C.c_void_p | None = None) -> C.c_void_p:
        root, found = PTR(), PTR()
        _from_handle(self._uia, hwnd, C.byref(root))
        try:
            descendants = 4
            _find_all(root, descendants, wanted or self._wanted, cache, C.byref(found))
        finally:
            release(root)
        return found

    def _read(self, hwnd: int) -> list[Control]:
        found, count = self._find(hwnd, self._cache), C.c_int()
        try:
            _length(found, C.byref(count))
            return [c for i in range(min(count.value, 400)) if (c := self._one(found, i))]
        finally:
            release(found)

    @contextmanager
    def _tabs(self, hwnd: int) -> Iterator[list[tuple[str, C.c_void_p]]]:
        """The tabs by their names, for as long as this is open."""
        found, count = self._find(hwnd, self._live, self._tabs_or_pages), C.c_int()
        tabs, pages, elements = [], [], []
        try:
            _length(found, C.byref(count))
            for i in range(min(count.value, 1000)):
                element, name, kind, r = PTR(), PTR(), C.c_int(), W.RECT()
                _element(found, i, C.byref(element))
                elements.append(element)
                _get_type(element, C.byref(kind))
                _get_rect(element, C.byref(r))
                if kind.value == _PAGE:
                    pages.append((r.left, r.top, r.right, r.bottom))
                    continue
                middle = (r.left + r.right) // 2, (r.top + r.bottom) // 2
                # A page can have tabs of its own. One that is scrolled away has no place.
                if r.right > r.left and any(_holds(page, *middle) for page in pages):
                    continue
                _get_name(element, C.byref(name))
                tabs.append((" ".join(_take(name).split()), element))
            yield tabs
        finally:
            for element in (*elements, found):
                release(element)

    def _tab_names(self, hwnd: int) -> list[str]:
        with self._tabs(hwnd) as tabs:
            return [name for name, _ in tabs]

    def _choose(self, hwnd: int, title: str) -> str:
        with self._tabs(hwnd) as tabs:
            i = meant(title, [name for name, _ in tabs])
            able = self._able(tabs[i][1], _SELECT) if i is not None else None
            if not able:
                return ""
            try:
                chosen = W.BOOL()
                _is_chosen(able, C.byref(chosen))
                if chosen:
                    return "there"
                _first(able)
                return "turned"
            finally:
                release(able)

    def _at(self, hwnd: int, x: int, y: int) -> tuple[C.c_void_p, str]:
        """The smallest control that holds this place, to be released, and its kind."""
        found, count, best = self._find(hwnd, self._live), C.c_int(), (1 << 60, PTR(), "")
        try:
            _length(found, C.byref(count))
            for i in range(count.value):
                element, kind, enabled, r = PTR(), C.c_int(), W.BOOL(), W.RECT()
                _element(found, i, C.byref(element))
                _get_type(element, C.byref(kind))
                _get_enabled(element, C.byref(enabled))
                _get_rect(element, C.byref(r))
                size = (r.right - r.left) * (r.bottom - r.top)
                holds = r.left <= x < r.right and r.top <= y < r.bottom
                if holds and enabled and size < best[0]:
                    element, best = best[1], (size, element, KINDS.get(kind.value, ""))
                if element:
                    release(element)
        finally:
            release(found)
        return best[1:]

    def _press(self, errand: _Errand, hwnd: int, x: int, y: int, double: bool, heard: bool) -> str:
        element, kind = self._at(hwnd, x, y)
        try:
            if kind == "field":
                return kind
            for pattern in (_INVOKE,) if double and kind == "item" else _CLICKS.get(kind, ()):
                if able := self._able(element, pattern):
                    try:
                        if heard and _is_silent(element, kind, pattern):
                            return ""
                        act = _first
                        if pattern is _EXPAND:  # a click on something open closes it
                            state = C.c_int()
                            _expand_state(able, C.byref(state))
                            act = _first if state.value == 0 else _second
                        if not errand.do(act, able):
                            return ""
                        if double and kind != "item":
                            errand.do(act, able)
                        return kind
                    finally:
                        release(able)
            return ""
        finally:
            if element:
                release(element)

    def _write(self, errand: _Errand, hwnd: int, x: int, y: int, text: str) -> bool:
        element, kind = self._at(hwnd, x, y)
        try:
            able = self._able(element, _VALUE) if kind == "field" else None
            if not able:
                return False
            try:
                fixed, old = W.BOOL(), PTR()
                _get_read_only(able, C.byref(fixed))
                if fixed:
                    return False
                _get_value(able, C.byref(old))
                whole = _take(old) + text
                new = PTR(_text(whole, len(whole.encode("utf-16-le")) // 2))
                try:
                    return errand.do(lambda able: _set_value(able, new), able)
                finally:
                    _free(new)
            finally:
                release(able)
        finally:
            if element:
                release(element)

    @staticmethod
    def _able(element: C.c_void_p, pattern: tuple[int, Guid]) -> C.c_void_p | None:
        able = PTR()
        try:
            _get_pattern(element, pattern[0], C.byref(pattern[1]), C.byref(able))
        except OSError:
            return None
        return able if able else None

    @staticmethod
    def _one(found: C.c_void_p, index: int) -> Control | None:
        element, name = PTR(), PTR()
        kind, enabled, r = C.c_int(), W.BOOL(), W.RECT()
        _element(found, index, C.byref(element))
        try:
            _get_enabled(element, C.byref(enabled))
            _get_type(element, C.byref(kind))
            _get_rect(element, C.byref(r))
            _get_name(element, C.byref(name))
            text = " ".join(_take(name).split())
        finally:
            release(element)
        label = KINDS.get(kind.value, "")
        seen = r.right - r.left > 3 and r.bottom - r.top > 3
        if not enabled or not seen or not (text or label == "field"):
            return None
        return Control(label, text[:80], r.left, r.top, r.right, r.bottom)


def _holds(area: tuple[int, int, int, int], x: int, y: int) -> bool:
    left, top, right, bottom = area
    return left <= x < right and top <= y < bottom


def _take(text: C.c_void_p) -> str:
    """The words in a string that Windows made, which is freed."""
    words = C.wstring_at(text) if text else ""
    _free(text)
    return words


def _is_silent(element: C.c_void_p, kind: str, pattern: tuple[int, Guid]) -> bool:
    """Whether the control would change without the click that its app may be listening for."""
    if pattern is _TOGGLE:
        name = PTR()
        _get_class(element, C.byref(name))
        return _take(name) != "ToggleSwitch"  # its apps listen for the change
    return kind == "option" and pattern is _SELECT
