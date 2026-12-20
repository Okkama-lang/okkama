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
- `main.ok`: routes and handlers; pages come from `Template2().render("name", params)`.
- `views/`: the templates (`.tok`, Mojolicious syntax with Okkama code), a layout
  and a field partial.
