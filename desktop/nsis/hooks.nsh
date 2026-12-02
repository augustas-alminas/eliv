; ELIV NSIS installer hooks (current-user install).
; Safely adds $INSTDIR to HKCU\Environment\Path on install and removes it on uninstall
; via eliv-desktop.exe (GUI subsystem, native Win32 Registry API), avoiding NSIS's
; 1024-char ReadRegStr truncation limit, preserving %VAR% entries, and avoiding any
; PowerShell subprocess, console flash, or nsExec plugin.

!include "WinMessages.nsh"

!macro NSIS_HOOK_POSTINSTALL
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $1 "$INSTDIR"
    System::Call 'Kernel32::SetEnvironmentVariableW(w "ELIV_INSTDIR", w r1)'
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --update-user-path add' $0
    ${If} $0 = 0
      SendMessage ${HWND_BROADCAST} ${WM_WININICHANGE} 0 "STR:Environment" /TIMEOUT=5000
    ${EndIf}
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  ${If} ${FileExists} "$INSTDIR\${MAINBINARYNAME}.exe"
    StrCpy $1 "$INSTDIR"
    System::Call 'Kernel32::SetEnvironmentVariableW(w "ELIV_INSTDIR", w r1)'
    ExecWait '"$INSTDIR\${MAINBINARYNAME}.exe" --update-user-path remove' $0
    ${If} $0 = 0
      SendMessage ${HWND_BROADCAST} ${WM_WININICHANGE} 0 "STR:Environment" /TIMEOUT=5000
    ${EndIf}
  ${EndIf}
!macroend
