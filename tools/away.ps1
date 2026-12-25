# 사용자가 PC를 쓰고 있는지 알려 준다. test.mjs가 켠다.
# 나오는 줄: "s <입력이 없던 ms> <1이면 방해하면 안 됨>" 1초마다, "back" 진짜 마우스나 키보드가 움직임
# 받는 줄: watch(지켜보기 시작) rest(그만) clean(시험이 남긴 창을 닫고 눌린 채인 단추를 놓음)
param([switch]$Any) # 시험용: 프로그램이 보낸 입력도 사용자로 친다
Add-Type -TypeDefinition @'
using System; using System.Runtime.InteropServices; using System.Text; using System.Threading;
public static class Away {
  [StructLayout(LayoutKind.Sequential)] struct Last { public uint cb, at; }
  [StructLayout(LayoutKind.Sequential)] struct Msg { public IntPtr h; public uint m; public IntPtr w, l; public uint t; public int x, y; }
  delegate IntPtr Hook(int n, IntPtr w, IntPtr l);
  delegate bool Each(IntPtr h, IntPtr p);
  [DllImport("user32.dll")] static extern bool GetLastInputInfo(ref Last l);
  [DllImport("shell32.dll")] static extern int SHQueryUserNotificationState(out int s);
  [DllImport("user32.dll")] static extern IntPtr SetWindowsHookEx(int id, Hook f, IntPtr m, uint t);
  [DllImport("user32.dll")] static extern bool UnhookWindowsHookEx(IntPtr h);
  [DllImport("user32.dll")] static extern IntPtr CallNextHookEx(IntPtr h, int n, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern int GetMessage(out Msg m, IntPtr h, uint a, uint b);
  [DllImport("user32.dll")] static extern bool PostThreadMessage(uint t, uint m, IntPtr w, IntPtr l);
  [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();
  [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] static extern IntPtr GetModuleHandle(string n);
  [DllImport("user32.dll")] static extern bool EnumWindows(Each f, IntPtr p);
  [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr h, StringBuilder s, int n);
  [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr h);
  [DllImport("user32.dll")] static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
  [DllImport("user32.dll")] static extern short GetAsyncKeyState(int k);
  [DllImport("user32.dll")] static extern void mouse_event(uint f, int x, int y, uint d, UIntPtr e);
  [DllImport("user32.dll")] static extern void keybd_event(byte k, byte s, uint f, UIntPtr e);
  static readonly object gate = new object();
  static void Say(string t) { lock (gate) { Console.Out.WriteLine(t); Console.Out.Flush(); } }
  static bool any; static int told; static Hook mouse, keys; static IntPtr a, b;
  static void Back() { int now = Environment.TickCount; if (now - told < 300 && told != 0) return; told = now; ThreadPool.QueueUserWorkItem(_ => Say("back")); }
  // 프로그램이 보낸 입력에는 표시가 붙어 온다
  static IntPtr Mouse(int n, IntPtr w, IntPtr l) { if (n >= 0 && (any || (Marshal.ReadInt32(l, 12) & 1) == 0)) Back(); return CallNextHookEx(IntPtr.Zero, n, w, l); }
  static IntPtr Keys(int n, IntPtr w, IntPtr l) { if (n >= 0 && (any || (Marshal.ReadInt32(l, 8) & 0x10) == 0)) Back(); return CallNextHookEx(IntPtr.Zero, n, w, l); }
  static void Rest() { if (a != IntPtr.Zero) UnhookWindowsHookEx(a); if (b != IntPtr.Zero) UnhookWindowsHookEx(b); a = b = IntPtr.Zero; }
  static void Clean() {
    if (GetAsyncKeyState(1) < 0) mouse_event(4, 0, 0, 0, UIntPtr.Zero);
    if (GetAsyncKeyState(2) < 0) mouse_event(16, 0, 0, 0, UIntPtr.Zero);
    foreach (byte k in new byte[] { 0x10, 0x11, 0x12, 0x5B }) if (GetAsyncKeyState(k) < 0) keybd_event(k, 0, 2, UIntPtr.Zero);
    string[] ours = TITLES;
    EnumWindows((h, p) => { var s = new StringBuilder(200); GetWindowText(h, s, 200); if (IsWindowVisible(h) && Array.Exists(ours, t => s.ToString().StartsWith(t, StringComparison.Ordinal))) PostMessage(h, 0x10, IntPtr.Zero, IntPtr.Zero); return true; }, IntPtr.Zero);
    Say("cleaned");
  }
  public static void Run(bool all) {
    any = all; mouse = Mouse; keys = Keys; uint me = GetCurrentThreadId();
    new Thread(() => { string l; while ((l = Console.In.ReadLine()) != null) PostThreadMessage(me, 0x8000u + (l == "watch" ? 1u : l == "rest" ? 2u : 3u), IntPtr.Zero, IntPtr.Zero); Environment.Exit(0); }) { IsBackground = true }.Start();
    new Thread(() => { while (true) { var i = new Last { cb = 8 }; GetLastInputInfo(ref i); int s; if (SHQueryUserNotificationState(out s) != 0) s = 0; Say("s " + (uint)((uint)Environment.TickCount - i.at) + " " + (s == 5 || s == 6 ? 0 : 1)); Thread.Sleep(1000); } }) { IsBackground = true }.Start();
    Msg m;
    while (GetMessage(out m, IntPtr.Zero, 0, 0) > 0) {
      if (m.m == 0x8001 && a == IntPtr.Zero) { told = 0; a = SetWindowsHookEx(14, mouse, GetModuleHandle(null), 0); b = SetWindowsHookEx(13, keys, GetModuleHandle(null), 0); Say(a != IntPtr.Zero && b != IntPtr.Zero ? "watching" : "blind"); }
      else if (m.m == 0x8002) Rest();
      else if (m.m == 0x8003) Clean();
    }
  }
}
'@.Replace('TITLES', 'new[] { "pc-photo-app", "pc-send-test", "pc-term-", "포맷 로컬 디스크 (Q:)", "pc-gate-app", "pc-quiet-", "pc-hand-", "pc-saved-" }')
[Away]::Run($Any)
