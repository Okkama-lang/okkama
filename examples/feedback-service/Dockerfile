# The site is two things: target/feedback_service.spb (the code, templates
# included) and assets/. The build stage makes the first, the image keeps both.
ARG OKKAMA_VERSION=0.14.0

FROM ghcr.io/okkama-lang/okkama:${OKKAMA_VERSION} AS build
USER root
WORKDIR /src
COPY . .
RUN blade build

FROM ghcr.io/okkama-lang/okkama:${OKKAMA_VERSION}
USER root
RUN mkdir /data && chown 10001:10001 /data
USER 10001:10001
WORKDIR /app
COPY --from=build /src/target/feedback_service.spb ./
COPY assets ./assets
ENV HOST=0.0.0.0 PORT=8080 FEEDBACK_DB=/data/feedback.db
VOLUME /data
EXPOSE 8080
CMD ["exec", "feedback_service.spb"]
