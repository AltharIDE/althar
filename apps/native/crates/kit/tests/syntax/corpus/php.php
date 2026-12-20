<?php
declare(strict_types=1);

namespace Althar\Store;

use JsonSerializable;

/** A thread's items. */
final class Store implements JsonSerializable
{
    public const LIMIT = 1000;
    private array $items = [];

    public function __construct(private readonly string $name = 'store') {}

    public function add(array $item): static
    {
        if (count($this->items) < self::LIMIT && isset($item['id'])) {
            $this->items[] = $item;
        }
        return $this;
    }

    public function jsonSerialize(): mixed
    {
        return ['name' => $this->name, 'count' => count($this->items), "label" => "Store {$this->name}"];
    }
}

$store = (new Store())->add(['id' => 'a'])->add(['id' => 2.5]);
echo json_encode($store), PHP_EOL;
?>
<p class="count"><?= htmlspecialchars((string) count([])) ?></p>
