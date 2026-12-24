import http from "node:http";
import { WebSocketServer } from "ws";
import { randomUUID } from "node:crypto";

const sessions = new Map();
function identify(request) {
  return sessions.get(request.headers.cookie);
}
const server = http.createServer((request, response) => {
  const send = (data) => {
    response.setHeader("Content-Type", "application/json");
    response.end(JSON.stringify(data));
  };
  if (request.url === "/health") return send({ fixture: "redstage-local" });
  if (request.url === "/session" && request.method === "POST") {
    const id = randomUUID();
    const cookie = "session=" + randomUUID();
    sessions.set(cookie, id);
    setTimeout(() => sessions.delete(cookie), 120000);
    response.setHeader("Set-Cookie", cookie + "; HttpOnly; SameSite=Strict");
    return send({ id });
  }
  if (request.url === "/graphql" && identify(request)) {
    let body = "";
    request.on("data", (chunk) => {
      body += chunk;
      if (body.length > 512) request.destroy();
    });
    request.on("end", () => {
      try {
        const { query } = JSON.parse(body);
        if (query === "{ me { id } }")
          return send({ data: { me: { id: identify(request) } } });
      } catch {}
      send({ errors: [{ message: "Invalid query" }] });
    });
    return;
  }
  response.writeHead(404).end();
});
new WebSocketServer({ server }).on("connection", (socket, request) => {
  socket.send(identify(request) ?? "unknown");
  socket.close();
});
server.listen(44100, "0.0.0.0");
