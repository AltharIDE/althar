#include <memory>
#include <string>
#include <vector>

namespace althar {

// A thread's items.
template <typename T>
class Store final {
public:
    explicit Store(std::size_t limit = 1'000) : limit_{limit} {}
    virtual ~Store() = default;

    auto add(T item) -> Store& {
        if (items_.size() < limit_) items_.push_back(std::move(item));
        return *this;
    }

    [[nodiscard]] constexpr std::size_t size() const noexcept { return items_.size(); }

    template <typename F>
    void each(F&& f) const {
        for (const auto& item : items_) f(item);
    }

private:
    std::vector<T> items_;
    std::size_t limit_;
};

}  // namespace althar

int main() {
    auto store = std::make_unique<althar::Store<std::string>>();
    store->add(std::string{"one"}).add(R"(raw "two")");
    static_assert(sizeof(int) >= 4, "int is small");
    return store->size() == 2 ? 0 : 1;
}
