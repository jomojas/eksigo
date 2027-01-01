"""Health, offline dictionaries, cover art and the error format."""

import hashlib
import logging

import pytest

from app import artwork, dictionaries


def test_health(client):
    assert client.get("/v1/health").json() == {"status": "ok"}


def test_dictionaries_list_matches_the_files(client):
    r = client.get("/v1/dictionaries")
    assert r.status_code == 200
    items = r.json()["dictionaries"]
    assert {d["lang"] for d in items} == {"en", "es", "fr", "ja", "ko", "zh"}
    for d in items:
        assert d["url"].startswith("https://api.test/dictionaries/")
        name = d["url"].rsplit("/", 1)[1]
        assert hashlib.sha256((dictionaries.DIR / name).read_bytes()).hexdigest() == d["sha256"]
        assert (dictionaries.DIR / name).stat().st_size == d["bytes"]


def test_dictionary_list_answers_304_when_unchanged(client):
    etag = client.get("/v1/dictionaries").headers["etag"]
    assert client.get("/v1/dictionaries", headers={"If-None-Match": etag}).status_code == 304


def test_dictionary_file(client):
    name = dictionaries.entries()[0]["file"]
    r = client.get(f"/dictionaries/{name}")
    assert r.status_code == 200 and "immutable" in r.headers["cache-control"]
    assert client.get("/dictionaries/../app.db").status_code == 404
    assert client.get("/dictionaries/nope.sqlite").json()["error"]["code"] == "not_found"


@pytest.mark.parametrize("url", ["ftp://example.com/a.jpg", "http://127.0.0.1/a.jpg", "http://localhost/a.jpg",
                                 "http://10.0.0.1/a.jpg", "http://169.254.169.254/latest/meta-data", "not a url"])  # fmt: skip
def test_art_refuses_non_public_urls(client, url):
    r = client.get("/v1/art", params={"url": url})
    assert r.status_code == 404 and r.json()["error"]["code"] == "not_found"


def test_art_serves_the_cached_copy(client, settings):
    url = "https://images.example/cover.jpg"
    cached = settings.data_dir / "artwork" / f"{hashlib.sha1(url.encode()).hexdigest()}.jpg"
    cached.parent.mkdir(parents=True)
    cached.write_bytes(b"\xff\xd8 fake jpeg")
    r = client.get("/v1/art", params={"url": url})
    assert r.status_code == 200 and r.content == b"\xff\xd8 fake jpeg" and r.headers["content-type"] == "image/jpeg"


def test_check_url_accepts_public_hosts(monkeypatch):
    monkeypatch.setattr(artwork.socket, "getaddrinfo", lambda host, port, **_: [(None, None, None, None, ("93.184.215.14", 0))])
    artwork.check_url("https://images.example/cover.jpg")


def test_art_connects_only_to_the_address_it_checked(monkeypatch):
    """A name that is public when it's checked and the server's own network a moment later."""
    answers = iter(["93.184.215.14", "127.0.0.1"])
    monkeypatch.setattr(artwork.socket, "getaddrinfo", lambda host, port, **_: [(None, None, None, None, (next(answers), port or 0))])
    connected = []
    monkeypatch.setattr(artwork.socket, "create_connection", lambda address, *_: connected.append(address))
    with pytest.raises(artwork.ArtworkError):
        artwork._fetch("http://rebind.example/cover.jpg")
    assert connected == []

    monkeypatch.setattr(artwork.socket, "getaddrinfo", lambda host, port, **_: [(None, None, None, None, ("93.184.215.14", port or 0))])
    with pytest.raises(OSError):
        monkeypatch.setattr(artwork.socket, "create_connection", lambda address, *_: connected.append(address) or (_ for _ in ()).throw(OSError("no")))
        artwork._connect(("cover.example", 443))
    assert connected == [("93.184.215.14", 443)], "the address, not the name"


def test_validation_errors_use_the_error_format(client):
    r = client.post("/v1/auth/apple", json={"identity_token": "short"})
    assert r.status_code == 400 and r.json()["error"]["code"] == "bad_request"


def test_unknown_paths(client):
    assert client.get("/v1/nothing-here").json()["error"]["code"] == "not_found"
    # v1's endpoints are gone.
    for path in ("/v1/breakdown", "/v1/purchases/apple", "/v1/practice/score"):
        assert client.post(path, json={}).status_code == 404


def test_the_access_log_leaves_out_queries():
    record = logging.LogRecord("uvicorn.access", logging.INFO, "", 0, '%s - "%s %s HTTP/%s" %d',
                               ("1.2.3.4:5", "GET", "/v1/auth/callback?code=secret&state=x", "1.1", 302), None)  # fmt: skip
    assert logging.getLogger("uvicorn.access").filter(record)
    assert record.getMessage() == '1.2.3.4:5 - "GET /v1/auth/callback HTTP/1.1" 302'
