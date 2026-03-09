FROM rust:1-slim-bullseye as builder

# Create a new empty shell project
WORKDIR /usr/src/app

# Install dependency dependencies: SQLite
RUN apt-get update && apt-get install -y libsqlite3-dev

# Copy the actual source code
COPY . .

# Build the real application for release
RUN cargo build --release
# 2. Runtime Stage
FROM debian:bullseye-slim

WORKDIR /app

# Install runtime dependencies required by sqlx and binary dynamically
RUN apt-get update && apt-get install -y libsqlite3-0 ca-certificates && \
    rm -rf /var/lib/apt/lists/*

# Copy the compiled binary from the builder stage
COPY --from=builder /usr/src/app/target/release/english_dictionary_gcide /usr/local/bin/english_dictionary_gcide

# The app requires assets/gcide to be present in order to parse them.
# We will copy the current host contents into the image so it works standalone.
COPY assets/gcide ./assets/gcide

# The app expects a database connection path, we can set `.env` variables or rely on fallback logic.
# The internal rust logic falls back to `sqlite://dictionary.db`.
# We simply ensure the runtime directory has write access for SQLite generation.
RUN chmod -R 777 /app

# Run the binary
CMD ["english_dictionary_gcide"]
