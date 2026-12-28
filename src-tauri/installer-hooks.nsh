; Lists CSV Lite in Windows' "Default apps", with all its file types on one page.
; The type names are those of "fileAssociations" in tauri.conf.json.

!define CAPABILITIES "Software\CSV Lite\Capabilities"

!macro NSIS_HOOK_POSTINSTALL
  WriteRegStr HKCU "${CAPABILITIES}" "ApplicationName" "CSV Lite"
  WriteRegStr HKCU "${CAPABILITIES}" "ApplicationDescription" "Fast read-only table viewer"
  WriteRegStr HKCU "${CAPABILITIES}\FileAssociations" ".csv" "CSV file"
  WriteRegStr HKCU "${CAPABILITIES}\FileAssociations" ".tsv" "TSV file"
  WriteRegStr HKCU "${CAPABILITIES}\FileAssociations" ".xlsx" "Excel workbook"
  WriteRegStr HKCU "${CAPABILITIES}\FileAssociations" ".xlsm" "Excel workbook"
  WriteRegStr HKCU "${CAPABILITIES}\FileAssociations" ".xls" "Excel workbook"
  WriteRegStr HKCU "${CAPABILITIES}\FileAssociations" ".ods" "OpenDocument spreadsheet"
  WriteRegStr HKCU "Software\RegisteredApplications" "CSV Lite" "${CAPABILITIES}"
!macroend

!macro NSIS_HOOK_POSTUNINSTALL
  DeleteRegValue HKCU "Software\RegisteredApplications" "CSV Lite"
  DeleteRegKey HKCU "Software\CSV Lite\Capabilities"
!macroend
