; Bộ cài theo người dùng (không cần quyền admin) cho Portable Software Hub.
; scripts/build-installer.ps1 truyền vào: VERSION, EXE_PATH, CRT_DIR, ICON, OUT_FILE.
Unicode true
!include MUI2.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include FileFunc.nsh
!include x64.nsh

!define APP "Portable Software Hub"
!define EXE "portable-software-hub.exe"
!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\PortableSoftwareHub"

Name "${APP}"
BrandingText "${APP} ${VERSION}"
OutFile "${OUT_FILE}"
RequestExecutionLevel user
; Để trống để .onInit phân biệt được có /D= hay không.
InstallDir ""
SetCompressor /SOLID lzma

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "${APP} sẽ được gỡ khỏi máy tính. Dữ liệu của bạn được giữ nguyên, gồm cài đặt, ứng dụng đã tải và khóa trong hai thư mục $APPDATA\PortableSoftwareHub và $PROFILE\PortableHub."
!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.FitConfirmText
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Vietnamese"

VIProductVersion "${VERSION}.0"
VIAddVersionKey /LANG=${LANG_VIETNAMESE} "ProductName" "${APP}"
VIAddVersionKey /LANG=${LANG_VIETNAMESE} "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_VIETNAMESE} "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=${LANG_VIETNAMESE} "FileDescription" "Bộ cài ${APP}"
VIAddVersionKey /LANG=${LANG_VIETNAMESE} "LegalCopyright" "${APP}"

; "1" khi Hub tự cập nhật (/S /RELAUNCH): chờ Hub đóng lâu hơn, xong thì mở lại Hub.
Var Relaunch

; Thử lại mỗi 250 ms. Còn lỗi thì cờ Errors vẫn bật.
!macro RetryTimes times command
  ${For} $1 1 ${times}
    ClearErrors
    ${command}
    ${IfNot} ${Errors}
      ${ExitFor}
    ${EndIf}
    Sleep 250
    SetErrors ; ${Errors} ở trên đã xóa cờ khi đọc.
  ${Next}
!macroend

; Khoảng 5 giây: phần mềm diệt virus hay giữ tệp vừa ghi trong chốc lát.
!macro Retry command
  !insertmacro RetryTimes 20 `${command}`
!macroend

!macro RetryOrAbort command text
  !insertmacro Retry `${command}`
  ${If} ${Errors}
    SetErrorLevel 2
    Abort "${text}"
  ${EndIf}
!macroend

; Exe đang chạy thì không mở để ghi được. Chỉ báo, không bao giờ tắt Hub: Hub có thể đang cài phần mềm khác.
!macro RefuseWhileRunning
  ${DoWhile} ${FileExists} "$INSTDIR\${EXE}"
    !insertmacro Retry `FileOpen $0 "$INSTDIR\${EXE}" a`
    ${IfNot} ${Errors}
      FileClose $0
      ${ExitDo}
    ${EndIf}
    ${If} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${APP} đang chạy. Hãy thoát ứng dụng rồi bấm Thử lại (Retry). Không thấy cửa sổ thì Hub đang ẩn ở khay hệ thống cạnh đồng hồ: bấm chuột phải vào icon Hub rồi chọn Thoát. Nếu Hub đang cài phần mềm, hãy chờ cài xong rồi mới thoát. Bấm Hủy (Cancel) để dừng, máy của bạn sẽ không bị thay đổi." /SD IDCANCEL IDCANCEL`
      SetErrorLevel 2
      Quit
    ${EndIf}
  ${Loop}
!macroend

!macro Install command
  !insertmacro RetryOrAbort `${command}` "Không ghi được tệp cài đặt. Hãy đóng ${APP} rồi chạy lại bộ cài."
!macroend

!macro Remove file
  !insertmacro RetryOrAbort `Delete "$INSTDIR\${file}"` "Không xóa được ${file}. Hãy đóng ${APP} rồi gỡ lại."
!macroend

Function .onInit
  ${IfNot} ${AtLeastWin10}
  ${OrIfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "${APP} cần Windows 10 64-bit trở lên." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  ; Không có /D=: nâng cấp ngay trong thư mục đã cài, thư mục đó không còn thì dùng mặc định.
  ${If} $INSTDIR == ""
    StrCpy $INSTDIR "$LOCALAPPDATA\Programs\PortableSoftwareHub"
    ReadRegStr $0 HKCU "${KEY}" "InstallLocation"
    ${If} $0 != ""
    ${AndIf} ${FileExists} "$0\*.*"
      StrCpy $INSTDIR $0
    ${EndIf}
  ${EndIf}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/RELAUNCH" $1
  ${IfNot} ${Errors}
  ${AndIf} ${Silent}
    StrCpy $Relaunch 1
    ; 55 giây ở đây và 5 giây trong RefuseWhileRunning: Hub vừa chạy bộ cài này và đang tự thoát.
    ${If} ${FileExists} "$INSTDIR\${EXE}"
      !insertmacro RetryTimes 220 `FileOpen $0 "$INSTDIR\${EXE}" a`
      ${IfNot} ${Errors}
        FileClose $0
      ${EndIf}
    ${EndIf}
  ${EndIf}
  !insertmacro RefuseWhileRunning
FunctionEnd

Function .onInstSuccess
  ${If} $Relaunch == 1
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
FunctionEnd

; Cài lỗi sau khi Hub đã đóng: người dùng vẫn phải có lại Hub. Hết giờ chờ ở .onInit thì không tới đây.
Function .onInstFailed
  ${If} $Relaunch == 1
  ${AndIf} ${FileExists} "$INSTDIR\${EXE}"
    Exec '"$INSTDIR\${EXE}"'
  ${EndIf}
FunctionEnd

Function un.onInit
  !insertmacro RefuseWhileRunning
FunctionEnd

; Ô chữ mặc định chỉ đủ 3 dòng, cắt mất đường dẫn dữ liệu: nới thành 7 dòng và đẩy dòng thư mục cài xuống.
; Trình gỡ không khai báo DPI-aware nên tọa độ pixel ở đây cố định (96 DPI), Windows tự phóng.
Function un.FitConfirmText
  System::Call 'user32::SetWindowPos(p $mui.UnConfirmPage.Text, p 0, i 0, i 0, i 450, i 95, i 0x14)'
  System::Call 'user32::SetWindowPos(p $mui.UnConfirmPage.DirectoryText, p 0, i 0, i 106, i 0, i 0, i 0x15)'
  System::Call 'user32::SetWindowPos(p $mui.UnConfirmPage.Directory, p 0, i 99, i 104, i 0, i 0, i 0x15)'
FunctionEnd

Section "Hub" SecHub
  SetOutPath $INSTDIR
  SetOverwrite try
  ; Exe đi trước: nếu Hub vừa được mở sau bước kiểm tra thì dừng khi chưa đổi gì.
  !insertmacro Install `File "/oname=${EXE}" "${EXE_PATH}"`
  ; Runtime Visual C++ đặt cạnh exe: bản trong System32 của máy có thể thiếu hoặc quá cũ.
  !insertmacro Install `File "${CRT_DIR}\msvcp140.dll"`
  !insertmacro Install `File "${CRT_DIR}\vcruntime140.dll"`
  !insertmacro Install `File "${CRT_DIR}\vcruntime140_1.dll"`
  !insertmacro Install `WriteUninstaller "$INSTDIR\uninstall.exe"`
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${EXE}"

  ; Nâng cấp thì không tạo lại shortcut Desktop mà người dùng đã xóa.
  ReadRegStr $0 HKCU "${KEY}" "DisplayVersion"
  ${If} $0 == ""
  ${OrIf} ${FileExists} "$DESKTOP\${APP}.lnk"
    CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${EXE}"
  ${EndIf}

  SectionGetSize ${SecHub} $0
  WriteRegStr HKCU "${KEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${KEY}" "Publisher" "${APP}"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" '"$INSTDIR\${EXE}",0'
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

; Chỉ xóa theo tên những gì bộ cài đã đặt. Không bao giờ đụng %APPDATA%\PortableSoftwareHub và %USERPROFILE%\PortableHub.
Section Uninstall
  !insertmacro Remove "${EXE}"
  !insertmacro Remove "msvcp140.dll"
  !insertmacro Remove "vcruntime140.dll"
  !insertmacro Remove "vcruntime140_1.dll"
  ; Từ đây không dừng khi lỗi: exe đã xóa rồi, và chạy với _?= thì trình gỡ không tự xóa được chính nó.
  !insertmacro Retry `Delete "$SMPROGRAMS\${APP}.lnk"`
  !insertmacro Retry `Delete "$DESKTOP\${APP}.lnk"`
  !insertmacro Retry `Delete "$INSTDIR\uninstall.exe"`
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${KEY}"
SectionEnd
