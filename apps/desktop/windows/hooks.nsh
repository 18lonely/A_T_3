; Phần thêm vào bộ cài NSIS của Tauri.

; Mẫu của Tauri tự tắt app đang chạy, và khi cài im lặng thì tắt mà không hỏi. App này có thể đang phát
; chương trình hoặc đang giữ camera, nên bộ cài không bao giờ được tắt nó: người dùng phải tự thoát.
!macro RMD_WAIT_FOR_EXIT ID
  rmd_check_${ID}:
  nsis_tauri_utils::FindProcess "${MAINBINARYNAME}.exe"
  Pop $R9
  ${If} $R9 = 0
    ${If} ${Silent}
      SetErrorLevel 5
      Quit
    ${EndIf}
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${PRODUCTNAME} đang chạy, có thể đang phát chương trình.$\n$\nMở app, chọn Kế hoạch → Thoát app, rồi bấm Retry. Nếu không thấy cửa sổ, tìm biểu tượng app ở khay hệ thống cạnh đồng hồ." IDRETRY rmd_check_${ID}
    SetErrorLevel 5
    Quit
  ${EndIf}
!macroend

!macro NSIS_HOOK_PREINSTALL
  !insertmacro RMD_WAIT_FOR_EXIT install
!macroend

!macro NSIS_HOOK_PREUNINSTALL
  !insertmacro RMD_WAIT_FOR_EXIT uninstall
!macroend

; "Xóa dữ liệu ứng dụng" của Tauri chỉ xóa bộ nhớ đệm giao diện. Cài đặt, mật khẩu camera và nhật ký nằm ở
; thư mục riêng, nên phải xóa thêm. Chỉ xóa đúng những file app tạo ra: người dùng có thể đã lưu kế hoạch
; vào cùng thư mục.
!macro NSIS_HOOK_POSTUNINSTALL
  ${If} $DeleteAppDataCheckboxState = 1
  ${AndIf} $UpdateMode <> 1
    SetShellVarContext current
    Delete "$APPDATA\RecMedia Director\settings.toml"
    Delete "$APPDATA\RecMedia Director\settings.toml.bad"
    Delete "$APPDATA\RecMedia Director\web-access.json"
    Delete "$APPDATA\RecMedia Director\web-access.json.bad"
    Delete "$APPDATA\RecMedia Director\ptz.json"
    Delete "$APPDATA\RecMedia Director\ptz.json.bad"
    Delete "$APPDATA\RecMedia Director\tally.json"
    Delete "$APPDATA\RecMedia Director\tally.json.bad"
    Delete "$APPDATA\RecMedia Director\midi.json"
    Delete "$APPDATA\RecMedia Director\midi.json.bad"
    Delete "$APPDATA\RecMedia Director\score.json"
    Delete "$APPDATA\RecMedia Director\score.json.bad"
    Delete "$APPDATA\RecMedia Director\ticker.json"
    Delete "$APPDATA\RecMedia Director\ticker.json.bad"
    Delete "$APPDATA\RecMedia Director\autosave.json"
    Delete "$APPDATA\RecMedia Director\autosave.json.bad"
    RMDir /r "$APPDATA\RecMedia Director\logos"
    RMDir "$APPDATA\RecMedia Director"
    RMDir /r "$LOCALAPPDATA\RecMedia Director\logs"
    RMDir /r "$LOCALAPPDATA\RecMedia Director\snapshots"
    RMDir "$LOCALAPPDATA\RecMedia Director"
  ${EndIf}
!macroend
