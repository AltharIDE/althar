# What Windows gives a screen reader of a program's window, a line of JSON for each thing in it: asked as Narrator asks, by UI
# Automation, so it is what the system passed on and not what the program meant to say. By the COM interfaces, as .NET's own
# wrapper knows neither a heading's level everywhere nor the ARIA properties: each is declared as far as what is called.
#
#   powershell -File windows.ps1 <process id>
param([Parameter(Mandatory)][int]$Process)
$ErrorActionPreference = 'Stop'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

[ComImport, Guid("352ffba8-0973-437c-a61f-f64cafd81df9"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface ICondition {}

[ComImport, Guid("14314595-b4bc-4055-95f2-58f2e42c9855"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IElements {
  int Length();
  IElement GetElement(int index);
}

[ComImport, Guid("d22108aa-8ac5-49a5-837b-37bbb3d7591e"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IElement {
  void SetFocus();
  void GetRuntimeId();
  void FindFirst();
  IElements FindAll(int scope, ICondition condition);
  void FindFirstBuildCache();
  void FindAllBuildCache();
  void BuildUpdatedCache();
  [return: MarshalAs(UnmanagedType.Struct)] object GetCurrentPropertyValue(int property);
}

[ComImport, Guid("30cbe57d-d9d0-452a-ab13-7ac5ac4825ee"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
public interface IAutomation {
  void CompareElements();
  void CompareRuntimeIds();
  void GetRootElement();
  IElement ElementFromHandle(IntPtr window);
  void ElementFromPoint();
  void GetFocusedElement();
  void GetRootElementBuildCache();
  void ElementFromHandleBuildCache();
  void ElementFromPointBuildCache();
  void GetFocusedElementBuildCache();
  void CreateTreeWalker();
  void ControlViewWalker();
  void ContentViewWalker();
  void RawViewWalker();
  ICondition RawViewCondition();
}

public static class Reader {
  // Each thing in the window, by the numbers UI Automation has for what is asked: its name, kind, whether it is open, the
  // level of a heading, and its ARIA role and properties.
  public static object[][] Read(IntPtr window) {
    var automation = (IAutomation)Activator.CreateInstance(
      Type.GetTypeFromCLSID(new Guid("ff48dba4-60ef-4201-aa87-54103eef594e")));
    var all = automation.ElementFromHandle(window).FindAll(7, automation.RawViewCondition());
    var read = new object[all.Length()][];
    for (var index = 0; index < read.Length; index++) {
      var one = all.GetElement(index);
      read[index] = Array.ConvertAll(new[] { 30005, 30003, 30070, 30173, 30101, 30102 }, one.GetCurrentPropertyValue);
    }
    return read;
  }
}
'@
$window = (Get-Process -Id $Process).MainWindowHandle
if ($window -eq [IntPtr]::Zero) { throw "The process $Process has no window" }
foreach ($one in [Reader]::Read($window)) {
  $name, $kind, $open, $level, $role, $aria = $one
  $facts = @{}
  foreach ($fact in "$aria" -split ';') {
    $key, $value = $fact -split '=', 2
    if ($key) { $facts[$key] = $value }
  }
  # Closed is 0 and open 1; what neither opens nor closes is 3. A heading's levels count from 80051, and 80050 is none.
  [ordered]@{
    role = if ($role) { "$role" } else { "$kind" }
    names = @("$name")
    level = if ($level -gt 80050) { $level - 80050 } elseif ($facts['level']) { [int]$facts['level'] } else { $null }
    expanded = switch ($open) { 0 { $false } 1 { $true } default { $null } }
    opens = $facts['haspopup']
    current = $facts['current']
  } | ConvertTo-Json -Compress
}
