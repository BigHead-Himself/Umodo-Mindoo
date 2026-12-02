"""File Explorer: the folder and the selected files of the ACTIVE tab of a window.

Windows 11 Explorer windows have tabs, each a shell window of its own in Shell.Application.Windows() with
the same top-level HWND, so asking "the window's" selection gets the first tab's. The tab shown is the first
"ShellTabWindowClass" child of the window (the one on top of the Z-order); each tab's IShellBrowser
(QueryService on its IWebBrowser2) answers GetWindow() with its own ShellTabWindowClass handle, which
picks the right shell window. (Lexikos' approach for AutoHotkey; tested here 2026-11-27 with two tabs.)
Call from a thread that called pythoncom.CoInitialize().
"""
from __future__ import annotations

import pythoncom
import win32com.client
import win32gui
from win32com.shell import shell

EXPLORER_CLASSES = ('CabinetWClass', 'ExploreWClass')
SVSI_SELECT, SVSI_DESELECTOTHERS, SVSI_ENSUREVISIBLE, SVSI_FOCUSED = 1, 4, 8, 16


def active_tab(top: int) -> int:
    return win32gui.FindWindowEx(top, 0, 'ShellTabWindowClass', None) or 0


def tab_window(w) -> int:
    """The ShellTabWindowClass handle of one shell window (an Explorer tab), 0 when it can't tell."""
    try:
        sp = w._oleobj_.QueryInterface(pythoncom.IID_IServiceProvider)
        sb = sp.QueryService(shell.IID_IShellBrowser, shell.IID_IShellBrowser)
        return int(sb.GetWindow())
    except Exception:
        return 0


def shell_windows(top: int | None = None) -> list:
    out = []
    try:
        for w in win32com.client.Dispatch('Shell.Application').Windows():
            try:
                if top is None or int(w.HWND) == int(top):
                    out.append(w)
            except Exception:
                continue
    except Exception:
        pass
    return out


def active_shell_window(top: int):
    """The shell window (IWebBrowser2) of the tab shown in Explorer window `top`, or None."""
    tabs = shell_windows(top)
    if not tabs:
        return None
    tab = active_tab(top)
    if tab:
        for w in tabs:
            if tab_window(w) == tab:
                return w
    return tabs[0] if len(tabs) == 1 else None


def selection(top: int) -> dict | None:
    """{folder, selected: [paths], focused, tabs} of the active tab, None when it isn't an Explorer window."""
    if win32gui.GetClassName(top) not in EXPLORER_CLASSES:
        return None
    w = active_shell_window(top)
    if w is None:
        return {'folder': None, 'selected': [], 'focused': None, 'tabs': len(shell_windows(top)), 'error': 'active tab not found'}
    out = {'folder': None, 'selected': [], 'focused': None, 'tabs': len(shell_windows(top))}
    try:
        doc = w.Document
        try:
            out['folder'] = doc.Folder.Self.Path
        except Exception:
            out['folder'] = str(w.LocationURL or '')
        items = doc.SelectedItems()
        out['selected'] = [items.Item(i).Path for i in range(min(items.Count, 200))]
        if items.Count > 200:
            out['more'] = items.Count - 200
        try:
            f = doc.FocusedItem
            out['focused'] = f.Path if f is not None else None
        except Exception:
            pass
    except Exception as e:  # e.g. "This PC", a search, a tab still loading
        out['error'] = str(e)[:200]
        try:
            out['folder'] = out['folder'] or str(w.LocationName)
        except Exception:
            pass
    return out
