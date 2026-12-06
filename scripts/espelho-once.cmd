@echo off
rem SPDX-License-Identifier: Apache-2.0
rem Sobe o espelho das mesas (so leitura, :8792) uma vez; o watchdog reinicia se cair.
cd /d "%~dp0.."
".\target\monster-espelho.exe">>logs\espelho.log 2>&1
