#!/usr/bin/env python3
"""Login HTTP mínimo para os bots do docker-compose.yml (serviço `login-stub`).

Responde ao POST de login com o personagem criado pelo setup.sh: a conta
0007@stressbot.com joga com o "StressBot 7". Não consulta o banco nem valida a
senha: ela segue na chave de sessão e quem confere é o servidor do jogo
(authType = "password", padrão do Crystal Server).
"""
import json
import re
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = 17777


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def reply(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):  # healthcheck
        self.reply(200, {"status": "ok"})

    def do_POST(self):
        raw = self.rfile.read(int(self.headers.get("Content-Length") or 0))
        try:
            request = json.loads(raw)
            email, password = str(request["email"]), str(request["password"])
        except (ValueError, KeyError, TypeError):
            return self.reply(400, {"errorMessage": "Invalid request."})
        account = re.fullmatch(r"(\d+)@stressbot\.com", email)
        if not account:
            return self.reply(200, {"errorMessage": f"Unknown bot account: {email}"})
        self.reply(200, {
            "session": {"sessionkey": f"{email}\n{password}"},
            "playdata": {
                "worlds": [],
                "characters": [{"worldid": 0, "name": f"StressBot {int(account[1])}"}],
            },
        })

    def log_message(self, *args):
        pass


class Server(ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 1024  # rajadas de login de muitos bots


Server(("127.0.0.1", PORT), Handler).serve_forever()
