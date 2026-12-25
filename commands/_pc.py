"""엔진에 말 거는 도우미. commands/의 파일이 함께 쓴다.

    from _pc import look, do, tables
    print(look("t1"))
    do({"click": "e3"}, {"key": "enter"})

명령 하나가 파일 하나다. 파일 첫 줄의 설명이 `pc` 사용법과 Claude의 도구 설명에 그대로 나온다.
승인이 필요한 동작에서는 PcError가 나고, 글에 승인 번호가 들어 있다.
"""
import io
import json
import os
import subprocess
import time

PIPE = os.environ.get("PC_PIPE", r"\\.\pipe\pc-engine")
WHO = os.environ.get("PC_WHO") or os.environ.get("CLAUDE_PID", "")  # 부른 세션


class PcError(Exception):
    pass


def ask(cmd, **args):
    line = json.dumps({"cmd": cmd, "who": WHO, **args}, ensure_ascii=False).encode() + b"\n"
    for _ in range(100):
        try:
            f = open(PIPE, "r+b", buffering=0)
            break
        except FileNotFoundError:
            raise PcError("엔진이 꺼져 있음") from None
        except OSError:  # 다른 요청을 받는 중
            time.sleep(0.02)
    else:
        raise PcError("엔진이 바쁨")
    with f:
        f.write(line)
        r = io.BufferedReader(f)
        head = r.readline()
        if not head:
            raise PcError("엔진이 답하지 않음")
        head = json.loads(head)
        if not head["ok"]:
            raise PcError(head["text"])
        return r.read(head["bytes"]) if head.get("bytes") else head["text"]


def look(target=None, find=None, all=False):
    return ask("look", window=target, find=find, all=all)


def do(*steps):
    return ask("do", steps=list(steps))


def shot(target):
    """PNG 바이트"""
    return ask("shot", window=target)


def tables(target):
    """크롬 탭의 표. [{"title": 제목, "rows": [[칸, …], …]}, …]

    상품처럼 되풀이되는 목록은 표 뒤에 "list": True로 붙고, 줄은 [글, 주소]다.
    """
    return json.loads(ask("table", target=target))


def sheet(name, cols, rows):
    """폰 승인 앱의 「결과」 표에 더한다"""
    exe = os.environ.get("PC_EXE") or os.path.join(os.environ["ProgramFiles"], "pc-engine", "pc.exe")
    r = subprocess.run([exe, "sheet", name, "-"], input=json.dumps({"cols": cols, "rows": rows}, ensure_ascii=False).encode(), capture_output=True)
    if r.returncode:
        raise PcError(r.stderr.decode(errors="replace").strip() or "표에 넣지 못함")
    return r.stdout.decode(errors="replace").strip()
