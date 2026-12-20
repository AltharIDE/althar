# Builds the app.
CARGO ?= cargo
TARGET := /tmp/target
SOURCES = $(wildcard src/*.rs) $(shell find crates -name '*.rs')

.PHONY: all check clean

all: build check

build: $(SOURCES)
	$(CARGO) build --release --target-dir $(TARGET)
	@echo "built $@ from $<"

check:
	$(CARGO) test -p althar-kit -- --nocapture

%.o: %.c
	$(CC) -c $(CFLAGS) $< -o $@

ifeq ($(OS),Windows_NT)
  EXE := .exe
else
  EXE :=
endif

clean:
	rm -rf $(TARGET)
