#!/usr/bin/env python3
import json
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT_FILE = sys.argv[1]
LOG_FILE = sys.argv[2]
LOCK = threading.Lock()
LONG_COMMANDS = 0
REQUESTS = 0


def log(message):
    with LOCK:
        with open(LOG_FILE, "a", encoding="utf-8") as handle:
            handle.write(message + "\n")


def sse(event, payload):
    return f"event: {event}\ndata: {json.dumps(payload)}\n\n"


def message_item(text):
    return {
        "type": "message",
        "role": "assistant",
        "content": [{"type": "output_text", "text": text}],
    }


def completed(output):
    return sse(
        "response.completed",
        {
            "type": "response.completed",
            "response": {
                "output": output,
                "usage": {
                    "input_tokens": 24,
                    "output_tokens": 8,
                    "input_tokens_details": {"cached_tokens": 0},
                },
            },
        },
    )


def text_chunks(first, second, tail_output):
    return [
        (
            sse(
                "response.output_text.delta",
                {"type": "response.output_text.delta", "delta": first},
            ),
            0,
        ),
        (
            sse(
                "response.output_text.delta",
                {"type": "response.output_text.delta", "delta": second},
            ),
            0.7,
        ),
        (completed(tail_output), 0),
    ]


def function_call_item(call_id, command, description):
    return {
        "type": "function_call",
        "call_id": call_id,
        "name": "bash",
        "arguments": json.dumps({"command": command, "description": description}),
    }


def call_reply(lead, call_id, command, description):
    item = function_call_item(call_id, command, description)
    return [
        (
            sse(
                "response.output_text.delta",
                {"type": "response.output_text.delta", "delta": lead},
            ),
            0,
        ),
        (
            sse(
                "response.output_item.done",
                {"type": "response.output_item.done", "item": item},
            ),
            5.0,
        ),
        (completed([item]), 0),
    ]


def last_user_turn(body):
    inputs = body.get("input")
    if not isinstance(inputs, list):
        return "", False
    last_index = -1
    last_text = ""
    for index, item in enumerate(inputs):
        if not isinstance(item, dict) or item.get("role") != "user":
            continue
        content = item.get("content")
        if isinstance(content, str):
            last_text = content
        elif isinstance(content, list):
            last_text = "".join(
                part.get("text", "")
                for part in content
                if isinstance(part, dict) and isinstance(part.get("text"), str)
            )
        last_index = index
    after = inputs[last_index + 1 :] if last_index >= 0 else []
    has_tool_output = any(
        isinstance(item, dict) and item.get("type") == "function_call_output"
        for item in after
    )
    return last_text, has_tool_output


def last_user_images(body):
    inputs = body.get("input")
    if not isinstance(inputs, list):
        return 0
    for item in reversed(inputs):
        if not isinstance(item, dict) or item.get("role") != "user":
            continue
        content = item.get("content")
        if not isinstance(content, list):
            return 0
        return sum(
            1
            for part in content
            if isinstance(part, dict) and part.get("type") == "input_image"
        )
    return 0


def choose_reply(body):
    global LONG_COMMANDS, REQUESTS
    user_text, tool_after_user = last_user_turn(body)
    images = last_user_images(body)
    with LOCK:
        REQUESTS += 1
        request_number = REQUESTS
        if "Run the long command" in user_text and not tool_after_user:
            LONG_COMMANDS += 1
            long_number = LONG_COMMANDS
        else:
            long_number = 0
    log(
        f"request={request_number} user={user_text!r} tool_after_user={tool_after_user} "
        f"images={images} long={long_number}"
    )
    if "Start projectless chat" in user_text:
        return text_chunks(
            "Projectless reply. ",
            "Ready for a task.",
            [message_item("Projectless reply. Ready for a task.")],
        )
    if "Update notes and run the check" in user_text:
        if tool_after_user:
            return text_chunks(
                "Check complete. ",
                "notes.txt was updated.",
                [message_item("Check complete. notes.txt was updated.")],
            )
        command = "printf 'alpha\\nbeta\\n' >> notes.txt && seq 1 14000 && printf 'FULL OUTPUT TAIL\\n'"
        return call_reply(
            "I will update notes.txt and run the check.",
            "call_check",
            command,
            "Append notes and run the output check",
        )
    if "Run the long command" in user_text:
        if long_number == 1:
            return call_reply(
                "Starting the long command.",
                "call_long",
                "sleep 30",
                "Wait for a long-running command",
            )
        return text_chunks(
            "Retry complete. ",
            "The long command was skipped.",
            [message_item("Retry complete. The long command was skipped.")],
        )
    if "Inspect the attached image" in user_text:
        if images == 1:
            return text_chunks(
                "Image received. ",
                "One attached image was included.",
                [message_item("Image received. One attached image was included.")],
            )
        return text_chunks(
            "Image missing. ",
            "No attached image was included.",
            [message_item("Image missing. No attached image was included.")],
        )
    return text_chunks(
        "Unexpected request. ",
        user_text,
        [message_item(f"Unexpected request: {user_text}")],
    )


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, format, *args):
        return

    def send_json(self, payload):
        body = json.dumps(payload).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)
        self.wfile.flush()

    def do_GET(self):
        if self.path.rstrip("/").endswith("/models"):
            self.send_json({"data": [{"id": "dot-fake"}]})
            return
        self.send_response(404)
        self.send_header("Content-Length", "0")
        self.end_headers()

    def do_POST(self):
        length = int(self.headers.get("content-length", "0"))
        raw = self.rfile.read(length) if length > 0 else b"{}"
        try:
            body = json.loads(raw.decode("utf-8"))
        except Exception:
            body = {}
        chunks = choose_reply(body)
        whole = "".join(part for part, _ in chunks).encode("utf-8")
        self.send_response(200)
        self.send_header("Content-Type", "text/event-stream")
        self.send_header("Content-Length", str(len(whole)))
        self.send_header("Connection", "close")
        self.end_headers()
        for part, delay in chunks:
            if delay:
                time.sleep(delay)
            try:
                self.wfile.write(part.encode("utf-8"))
                self.wfile.flush()
            except (BrokenPipeError, ConnectionResetError):
                return


def main():
    open(LOG_FILE, "w", encoding="utf-8").close()
    server = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    port = server.server_address[1]
    with open(PORT_FILE, "w", encoding="utf-8") as handle:
        handle.write(f"{port}\n")
    log(f"listening {port}")
    server.serve_forever()


if __name__ == "__main__":
    main()
