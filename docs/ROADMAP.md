# Roadmap

[Feature scope and acceptance](PARITY.md) is the compatibility checklist.

1. **Foundation — implemented:** streaming HTTP/CONNECT; pinned DNS/IP dialing; mTLS/CRLs; service ACLs and modes; hooks; metrics; reload; idle/lifetime limits; bounded shutdown. [Run the tests](TESTING.md).
2. **Protocol parity:** differential upstream fixtures, WebSocket upgrades, proxy chaining, then optional MITM with complete authorization tests.
3. **Performance:** use the [local harness](PERFORMANCE.md), profile under representative load, add identity-safe connection pooling, and compare against Go before making performance claims.
4. **Release:** fuzz parsers and authority handling, soak-test memory/capacity, document compatibility exceptions, and complete security review.
