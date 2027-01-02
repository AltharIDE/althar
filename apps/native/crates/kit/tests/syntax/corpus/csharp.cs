using System;
using System.Collections.Generic;
using System.Linq;

namespace Althar.Store;

/// <summary>A thread's items.</summary>
public sealed record Item(string Id, Kind Kind = Kind.Reply);

public enum Kind { Reply, Tool }

public class Store<T> : IEnumerable<T> where T : class
{
    private const int Limit = 1_000;
    private readonly List<T> _items = new();

    public int Count => _items.Count;

    public async Task<int> LoadAsync(IAsyncEnumerable<T> source)
    {
        await foreach (var item in source)
        {
            if (_items.Count >= Limit) break;
            _items.Add(item);
        }
        return _items.Count;
    }

    public string Label(Item? item) => item switch
    {
        { Kind: Kind.Reply } => $"Reply {item.Id}",
        null => "none",
        _ => @"Tool \path",
    };

    public IEnumerator<T> GetEnumerator() => _items.GetEnumerator();
    System.Collections.IEnumerator System.Collections.IEnumerable.GetEnumerator() => GetEnumerator();
}
