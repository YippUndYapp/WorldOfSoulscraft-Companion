"""Aufrufstellen aus dem Absturz-Protokoll in Funktion, Datei und Zeile übersetzen.

python tools/stelle.py <Exe> "<Zeile aus app.log>"     Exe und .pdb müssen aus demselben Bau stammen und nebeneinander liegen.
"""
import ctypes, os, re, sys
from ctypes import wintypes as w


class Symbol(ctypes.Structure):
    _fields_ = [("size", w.ULONG), ("type", w.ULONG), ("reserved", ctypes.c_uint64 * 2), ("index", w.ULONG), ("length", w.ULONG),
                ("base", ctypes.c_uint64), ("flags", w.ULONG), ("value", ctypes.c_uint64), ("address", ctypes.c_uint64),
                ("register", w.ULONG), ("scope", w.ULONG), ("tag", w.ULONG), ("name_length", w.ULONG), ("max_name", w.ULONG),
                ("name", ctypes.c_char * 1024)]


class Line(ctypes.Structure):
    _fields_ = [("size", w.DWORD), ("key", ctypes.c_void_p), ("number", w.DWORD), ("file", ctypes.c_char_p), ("address", ctypes.c_uint64)]


exe, text = os.path.abspath(sys.argv[1]), sys.argv[2]
dbg, process, base = ctypes.WinDLL("dbghelp", use_last_error=True), w.HANDLE(1), 0x10000000
dbg.SymLoadModuleExW.argtypes = [w.HANDLE, w.HANDLE, w.LPCWSTR, w.LPCWSTR, ctypes.c_uint64, w.DWORD, w.LPVOID, w.DWORD]
dbg.SymLoadModuleExW.restype = ctypes.c_uint64
dbg.SymFromAddr.argtypes = [w.HANDLE, ctypes.c_uint64, ctypes.POINTER(ctypes.c_uint64), ctypes.POINTER(Symbol)]
dbg.SymGetLineFromAddr64.argtypes = [w.HANDLE, ctypes.c_uint64, ctypes.POINTER(w.DWORD), ctypes.POINTER(Line)]
dbg.SymSetOptions(0x12)  # Namen lesbar, Zeilen laden
if not dbg.SymInitializeW(process, os.path.dirname(exe), False) or not dbg.SymLoadModuleExW(process, None, exe, None, base, 0, None, 0):
    raise SystemExit("Symbole nicht geladen: Fehler %d" % ctypes.get_last_error())
for module, offset in re.findall(r"(\S+)\+0x([0-9a-f]+)", text):
    symbol, line = Symbol(size=88, max_name=1023), Line(size=ctypes.sizeof(Line))
    address, found = base + int(offset, 16), ""
    if module.lower() == os.path.basename(exe).lower():
        if dbg.SymFromAddr(process, address, ctypes.byref(ctypes.c_uint64()), ctypes.byref(symbol)):
            found = symbol.name.decode()
        if dbg.SymGetLineFromAddr64(process, address, ctypes.byref(w.DWORD()), ctypes.byref(line)):
            found += "  %s:%d" % (line.file.decode(), line.number)
    print("%s+0x%s  %s" % (module, offset, found))
