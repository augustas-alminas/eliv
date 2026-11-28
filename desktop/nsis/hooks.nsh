; ELIV NSIS installer hooks (current-user install).
; Safely adds $INSTDIR to HKCU\Environment\Path on install and removes it on uninstall
; via PowerShell + .NET Registry API (RegistryValueOptions::DoNotExpandEnvironmentNames),
; avoiding NSIS's 1024-char ReadRegStr truncation limit, preserving %VAR% entries, and
; passing $INSTDIR through ELIV_INSTDIR to avoid any path-quoting issues.

!include "WinMessages.nsh"

!macro NSIS_HOOK_POSTINSTALL
  System::Call 'Kernel32::SetEnvironmentVariableW(w "ELIV_INSTDIR", w "$INSTDIR")'
  nsExec::ExecToStack "powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -Command $$dir = $$env:ELIV_INSTDIR.TrimEnd('\'); $$key = [Microsoft.Win32.Registry]::CurrentUser.CreateSubKey('Environment'); $$cur = $$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames); $$kind = if ($$key.GetValueNames() -contains 'Path') { $$key.GetValueKind('Path') } else { [Microsoft.Win32.RegistryValueKind]::ExpandString }; $$parts = @($$cur -split ';' | Where-Object { $$_.Trim() -ne '' }); if (-not ($$parts | Where-Object { $$_.Trim().TrimEnd('\') -ieq $$dir })) { $$parts += $$dir; $$key.SetValue('Path', ($$parts -join ';'), $$kind) }; $$key.Close()"
  Pop $0
  Pop $1
  SendMessage ${HWND_BROADCAST} ${WM_WININICHANGE} 0 "STR:Environment" /TIMEOUT=5000
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  System::Call 'Kernel32::SetEnvironmentVariableW(w "ELIV_INSTDIR", w "$INSTDIR")'
  nsExec::ExecToStack "powershell.exe -NoProfile -NonInteractive -WindowStyle Hidden -ExecutionPolicy Bypass -Command $$dir = $$env:ELIV_INSTDIR.TrimEnd('\'); $$key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $$true); if ($$key -ne $$null -and ($$key.GetValueNames() -contains 'Path')) { $$cur = $$key.GetValue('Path', '', [Microsoft.Win32.RegistryValueOptions]::DoNotExpandEnvironmentNames); $$kind = $$key.GetValueKind('Path'); $$parts = @($$cur -split ';' | Where-Object { $$_.Trim() -ne '' -and $$_.Trim().TrimEnd('\') -ine $$dir }); $$key.SetValue('Path', ($$parts -join ';'), $$kind) }; if ($$key -ne $$null) { $$key.Close() }"
  Pop $0
  Pop $1
  SendMessage ${HWND_BROADCAST} ${WM_WININICHANGE} 0 "STR:Environment" /TIMEOUT=5000
!macroend
