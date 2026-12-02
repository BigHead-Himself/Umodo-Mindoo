"""UI Automation (comtypes): the element under a point, a browser's address bar, tab items.

Use from one thread that called comtypes.CoInitialize() (the capture's context thread).
"""
from __future__ import annotations

import ctypes
import ctypes.wintypes as W

import comtypes
import comtypes.client

_uia = None
_mod = None

CONTROL_TYPES = {
    50000: 'Button', 50001: 'Calendar', 50002: 'CheckBox', 50003: 'ComboBox', 50004: 'Edit', 50005: 'Hyperlink',
    50006: 'Image', 50007: 'ListItem', 50008: 'List', 50009: 'Menu', 50010: 'MenuBar', 50011: 'MenuItem',
    50012: 'ProgressBar', 50013: 'RadioButton', 50014: 'ScrollBar', 50015: 'Slider', 50016: 'Spinner',
    50017: 'StatusBar', 50018: 'Tab', 50019: 'TabItem', 50020: 'Text', 50021: 'ToolBar', 50022: 'ToolTip',
    50023: 'Tree', 50024: 'TreeItem', 50025: 'Custom', 50026: 'Group', 50027: 'Thumb', 50028: 'DataGrid',
    50029: 'DataItem', 50030: 'Document', 50031: 'SplitButton', 50032: 'Window', 50033: 'Pane', 50034: 'Header',
    50035: 'HeaderItem', 50036: 'Table', 50037: 'TitleBar', 50038: 'Separator', 50039: 'SemanticZoom', 50040: 'AppBar',
}
UIA_ControlTypePropertyId = 30003
UIA_NamePropertyId = 30005
UIA_AutomationIdPropertyId = 30011
UIA_ValueValuePropertyId = 30045
UIA_InvokePatternId = 10000
UIA_SelectionItemPatternId = 10010
UIA_ValuePatternId = 10002
TreeScope_Children, TreeScope_Descendants = 2, 4


def uia():
    global _uia, _mod
    if _uia is None:
        _mod = comtypes.client.GetModule('UIAutomationCore.dll')
        _uia = comtypes.client.CreateObject('{ff48dba4-60ef-4201-aa87-54103eef594e}', interface=_mod.IUIAutomation)
    return _uia


def mod():
    uia()
    return _mod


def describe(el) -> dict:
    out = {}
    try:
        out['name'] = (el.CurrentName or '')[:200]
        out['type'] = CONTROL_TYPES.get(el.CurrentControlType, str(el.CurrentControlType))
        out['class'] = (el.CurrentClassName or '')[:80]
        aid = el.CurrentAutomationId
        if aid:
            out['id'] = aid[:80]
        r = el.CurrentBoundingRectangle
        out['rect'] = [r.left, r.top, r.right, r.bottom]
    except Exception:
        pass
    return out


def element_at(x: int, y: int) -> dict:
    """What is under the point (a click): name, control type, class, automation id, bounds, and its parent's
    name (a list's or a toolbar's) when the element has none."""
    try:
        el = uia().ElementFromPoint(W.POINT(x, y))
    except Exception as e:
        return {'error': str(e)[:120]}
    d = describe(el)
    if not d.get('name'):
        try:
            walker = uia().ControlViewWalker
            p = walker.GetParentElement(el)
            if p:
                d['parent'] = describe(p)
        except Exception:
            pass
    return d


_address_cache: dict[int, object] = {}


def address_bar(hwnd: int, exe: str) -> str | None:
    """The text of a browser's address bar (Chrome, Edge, Brave, Opera, Vivaldi: the toolbar's first Edit;
    Firefox: the urlbar), None when there is none. The element is cached per window."""
    el = _address_cache.get(hwnd)
    if el is not None:
        try:
            v = el.GetCurrentPropertyValue(UIA_ValueValuePropertyId)
            return str(v) if v is not None else None
        except Exception:
            _address_cache.pop(hwnd, None)
    try:
        root = uia().ElementFromHandle(hwnd)
        cond = uia().CreatePropertyCondition(UIA_ControlTypePropertyId, 50004)  # Edit
        if exe.lower() == 'firefox.exe':
            c2 = uia().CreatePropertyCondition(UIA_AutomationIdPropertyId, 'urlbar-input')
            el = root.FindFirst(TreeScope_Descendants, uia().CreateAndCondition(cond, c2))
        else:
            el = root.FindFirst(TreeScope_Descendants, cond)
        if not el:
            return None
        _address_cache[hwnd] = el
        v = el.GetCurrentPropertyValue(UIA_ValueValuePropertyId)
        return str(v) if v is not None else None
    except Exception:
        return None


def forget(hwnd: int) -> None:
    _address_cache.pop(hwnd, None)


def find_all(hwnd: int, control_type: int) -> list:
    root = uia().ElementFromHandle(hwnd)
    arr = root.FindAll(TreeScope_Descendants, uia().CreatePropertyCondition(UIA_ControlTypePropertyId, control_type))
    return [arr.GetElement(i) for i in range(arr.Length)]


def invoke(el) -> None:
    p = el.GetCurrentPattern(UIA_InvokePatternId)
    p.QueryInterface(mod().IUIAutomationInvokePattern).Invoke()


def select(el) -> None:
    p = el.GetCurrentPattern(UIA_SelectionItemPatternId)
    p.QueryInterface(mod().IUIAutomationSelectionItemPattern).Select()
