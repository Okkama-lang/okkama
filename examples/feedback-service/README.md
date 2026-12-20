# Feedback service

A feedback form: name, surname, email and text. The input is checked; a valid
message is stored in SQLite and the person is redirected to a thank-you page,
an invalid one gets the same form back with what was typed and the errors under
the fields (status 422).

```sh
blade run
open http://127.0.0.1:8080/feedback
```

- `feedback.ok`: what a feedback message is, how it checks and saves itself.
- `main.ok`: routes and handlers; pages come from `Template2().render(=> "feedback/form", feedback: …)`.
- `assets/`: CSS, scripts and pictures, served at `/assets/`.
- `views/`: the templates (`.tok`, Mojolicious syntax with Okkama code), a layout
  and a field partial.

## Deploy

`blade build` compiles the code and every template into one file,
`target/feedback_service.spb`; the `.tok` files are not needed after that. A
running site is the Okkama runtime, that file and `assets/`. The Dockerfile
builds it in one stage and copies the two into the runtime image:

```sh
docker build -t feedback-service .
docker run --rm -p 8080:8080 -v feedback-data:/data feedback-service
```

| Variable      | Default       | In the image          |
|---------------|---------------|-----------------------|
| `HOST`        | `127.0.0.1`   | `0.0.0.0`             |
| `PORT`        | `8080`        | `8080`                |
| `FEEDBACK_DB` | `feedback.db` | `/data/feedback.db`   |

The database lives in the `/data` volume, so it survives a new image.

## Automated check

From the repository root, with the built toolchain:

```sh
OKKAMA=/path/to/okkama BLADE=/path/to/blade python3 examples/feedback-service/check.py
```

The check builds a temporary copy, starts the built server on a free loopback
port with a temporary SQLite database, and checks the form, validation (422),
redirect, saved name on the thanks page and CSS. It stops only its own server.
Run this network check in Docker on macOS; the Blade integration test runs it
on Linux in CI.
