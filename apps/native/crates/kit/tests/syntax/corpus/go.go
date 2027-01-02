// Package store keeps a thread's items.
package store

import (
	"context"
	"errors"
	"fmt"
)

// ErrGone is returned for an item that went.
var ErrGone = errors.New("gone")

const limit = 1 << 10

type Item struct {
	ID   string `json:"id"`
	Kind string `json:"kind,omitempty"`
	At   int64
}

type Reader interface {
	Read(ctx context.Context, from int) ([]Item, error)
}

func (s *Store) Read(ctx context.Context, from int) (items []Item, err error) {
	defer func() {
		if r := recover(); r != nil {
			err = fmt.Errorf("read %d: %v", from, r)
		}
	}()
	select {
	case <-ctx.Done():
		return nil, ctx.Err()
	default:
	}
	for i, item := range s.items[from:] {
		if i >= limit {
			break
		}
		items = append(items, item)
	}
	ch := make(chan map[string]int, 3)
	go func() { ch <- map[string]int{"a": 1} }()
	return items, nil
}
