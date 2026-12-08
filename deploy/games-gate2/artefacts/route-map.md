adapt.eb4f4448.json: compiled order (5 routes)
  1. reverse_proxy 127.0.0.1:8096   path /api/games/g /api/games/g/* /api/games/registry/* /api/records /api/records/* /api/apps /api/apps/*
  2. reverse_proxy 127.0.0.1:8095   path /api/games/verifiers ; method POST
  3. reverse_proxy 127.0.0.1:8095   path /api/games/* ; NOT path /api/games/g /api/games/g/* /api/games/registry/*
  4. respond 404                    path /internal/*
  5. reverse_proxy 127.0.0.1:8081   (catch-all, no matcher)

adapt.e36983eb.json: compiled order (4 routes)
  1. reverse_proxy 127.0.0.1:8095   path /api/games/verifiers ; method POST
  2. reverse_proxy 127.0.0.1:8095   path /api/games/* ; NOT path /api/games/g /api/games/g/* /api/games/registry/*
  3. respond 404                    path /internal/*
  4. reverse_proxy 127.0.0.1:8081   (catch-all, no matcher)

  methodpath                                     before                         after
→ GET   /api/records/status                      reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ GET   /api/games/g                             reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ GET   /api/games/g/abc                         reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ POST  /api/games/g                             reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ POST  /api/games/g/abc/results                 reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ GET   /api/games/g/abc/proof/2026-12-04        reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ POST  /api/games/g/abc/rotate-key              reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ GET   /api/games/registry/days/2026-12-04      reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ POST  /api/records                             reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ GET   /api/records/days/2026-12-04             reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ GET   /api/records/v1                          reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ GET   /api/records/v1/status                   reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ GET   /api/records/v1/chains/2/days            reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ POST  /api/apps                                reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ GET   /api/apps/abc                            reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ POST  /api/apps/abc/rotate-key                 reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
→ GET   /api/apps/abc/proof/2026-12-04           reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8096
  GET   /api/recordsXYZ                          reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8081
  GET   /api/appsXYZ                             reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8081
  GET   /api/games/registryXYZ                   reverse_proxy 127.0.0.1:8095   reverse_proxy 127.0.0.1:8095
  GET   /api/games/gXYZ                          reverse_proxy 127.0.0.1:8095   reverse_proxy 127.0.0.1:8095
  GET   /api/games/status                        reverse_proxy 127.0.0.1:8095   reverse_proxy 127.0.0.1:8095
  GET   /api/games/explore                       reverse_proxy 127.0.0.1:8095   reverse_proxy 127.0.0.1:8095
  GET   /api/games/grid/day                      reverse_proxy 127.0.0.1:8095   reverse_proxy 127.0.0.1:8095
  GET   /api/games/grid/answers                  reverse_proxy 127.0.0.1:8095   reverse_proxy 127.0.0.1:8095
  POST  /api/games/events                        reverse_proxy 127.0.0.1:8095   reverse_proxy 127.0.0.1:8095
  POST  /api/games/verifiers                     reverse_proxy 127.0.0.1:8095   reverse_proxy 127.0.0.1:8095
  GET   /internal/v1/anchor                      respond 404                    respond 404
  POST  /internal/v1/anchor                      respond 404                    respond 404
  GET   /api/validate                            reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8081
  GET   /                                        reverse_proxy 127.0.0.1:8081   reverse_proxy 127.0.0.1:8081

paths whose handler changes: 17
routes not exercised by this probe set: none
