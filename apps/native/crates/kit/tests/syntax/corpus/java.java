package dev.althar.store;

import java.util.*;
import java.util.function.Function;

/** A thread's items. */
@SuppressWarnings("unchecked")
public final class Store<T extends Comparable<T>> implements Iterable<T> {
    private static final int LIMIT = 0x3E8;
    private final List<T> items = new ArrayList<>();

    public Store(Collection<? extends T> from) {
        for (T item : from) {
            if (items.size() >= LIMIT) break;
            items.add(item);
        }
    }

    @Override
    public Iterator<T> iterator() {
        return items.iterator();
    }

    public <R> List<R> map(Function<? super T, ? extends R> f) {
        var out = new ArrayList<R>(items.size());
        items.forEach(item -> out.add(f.apply(item)));
        return out;
    }

    public static void main(String[] args) throws Exception {
        char c = 'x';
        long big = 10_000_000L;
        double d = 1.5e-3d;
        String text = """
            A text block, "quoted".
            """;
        System.out.printf("%s %c %d %f%n", text, c, big, d);
    }
}
