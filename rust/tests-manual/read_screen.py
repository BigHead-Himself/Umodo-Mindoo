r"""Prints the console screen of a process (a hidden chat's claude): read_screen.py <pid>."""
import ctypes, ctypes.wintypes as W, sys
k = ctypes.WinDLL('kernel32', use_last_error=True)
k.FreeConsole()
if not k.AttachConsole(int(sys.argv[1])):
    sys.exit(1)
k.CreateFileW.restype = W.HANDLE
h = k.CreateFileW('CONOUT$', 0xC0000000, 3, None, 3, 0, None)
class COORD(ctypes.Structure): _fields_ = [('X', W.SHORT), ('Y', W.SHORT)]
class SR(ctypes.Structure): _fields_ = [('L', W.SHORT), ('T', W.SHORT), ('R', W.SHORT), ('B', W.SHORT)]
class CSBI(ctypes.Structure): _fields_ = [('size', COORD), ('cur', COORD), ('attr', W.WORD), ('win', SR), ('max', COORD)]
ci = CSBI(); k.GetConsoleScreenBufferInfo(h, ctypes.byref(ci))
rows = []
for y in range(max(0, ci.win.T), ci.win.B + 1):
    buf = ctypes.create_unicode_buffer(ci.size.X + 1); n = W.DWORD()
    k.ReadConsoleOutputCharacterW(h, buf, ci.size.X, COORD(0, y), ctypes.byref(n))
    rows.append(buf.value.rstrip())
k.FreeConsole()
sys.stdout.reconfigure(encoding='utf-8')
print('\n'.join(rows))
