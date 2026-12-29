; Instalador para el usuario actual (no pide permisos de administrador).
; Uso: makensis -DVERSION=1.0.0 -DBINARY=ruta\markdocs.exe packaging\windows.nsi
Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include MUI2.nsh
!include FileFunc.nsh

!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Markdocs"
; Identificador que electron-builder dio a las versiones 0.x.
!define OLD_ID "b4b6eaf1-0480-54c3-adf2-3086350c4ab6"

Name "Markdocs"
OutFile "..\dist\Markdocs-${VERSION}-win-x64.exe"
InstallDir "$LOCALAPPDATA\Programs\Markdocs"
InstallDirRegKey HKCU "Software\Markdocs" "InstallDir"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Markdocs"
VIAddVersionKey "FileDescription" "Instalador de Markdocs"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT"

!define MUI_ICON "..\app\assets\icon.ico"
!define MUI_UNICON "..\app\assets\icon.ico"
!define MUI_FINISHPAGE_RUN "$INSTDIR\Markdocs.exe"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "English"

Section
  ; La versión con Electron se quita con su propio desinstalador, que conserva
  ; la biblioteca (está en %APPDATA%\Markdocs).
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLD_ID}" "UninstallString"
  ReadRegStr $1 HKCU "Software\${OLD_ID}" "InstallLocation"
  ${If} $0 != ""
  ${AndIf} $1 != ""
    DetailPrint "Quitando la versión anterior…"
    ExecWait '"$1\Uninstall Markdocs.exe" /S /currentuser _?=$1'
    Delete "$1\Uninstall Markdocs.exe"
    RMDir "$1"
  ${EndIf}

  SetOutPath "$INSTDIR"
  ClearErrors
  File "/oname=Markdocs.exe" "${BINARY}"
  ${If} ${Errors}
    MessageBox MB_ICONSTOP "Cierra Markdocs y vuelve a ejecutar el instalador." /SD IDOK
    Abort
  ${EndIf}
  File "..\LICENSE"
  File "..\THIRD-PARTY.md"
  WriteUninstaller "$INSTDIR\Desinstalar.exe"
  CreateShortCut "$SMPROGRAMS\Markdocs.lnk" "$INSTDIR\Markdocs.exe"
  CreateShortCut "$DESKTOP\Markdocs.lnk" "$INSTDIR\Markdocs.exe"

  WriteRegStr HKCU "Software\Markdocs" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "DisplayName" "Markdocs"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\Markdocs.exe"
  WriteRegStr HKCU "${KEY}" "Publisher" "omarmendozaaa"
  WriteRegStr HKCU "${KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\Desinstalar.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\Desinstalar.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${KEY}" "EstimatedSize" $0
SectionEnd

Section "Uninstall"
  ; Solo lo instalado: ni la biblioteca ni los documentos convertidos.
  Delete "$INSTDIR\Markdocs.exe"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\THIRD-PARTY.md"
  Delete "$INSTDIR\Desinstalar.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Markdocs.lnk"
  Delete "$DESKTOP\Markdocs.lnk"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegKey HKCU "Software\Markdocs"
SectionEnd
