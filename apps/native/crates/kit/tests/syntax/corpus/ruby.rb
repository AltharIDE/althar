# frozen_string_literal: true

require 'json'

module Althar
  # A thread's items.
  class Store
    include Enumerable
    attr_reader :items

    LIMIT = 1_000

    def initialize(items = [], limit: LIMIT)
      @items = items.first(limit)
      @@made ||= 0
      @@made += 1
    end

    def each(&block)
      @items.each(&block)
    end

    def label(item)
      case item[:kind]
      when :reply then "Reply #{item[:id]}"
      when 'tool', /tool_\d+/ then %(Tool #{item})
      else 'none'
      end
    end

    def self.load(path) = new(JSON.parse(File.read(path), symbolize_names: true))
  end
end

store = Althar::Store.new([{ id: 'a', kind: :reply }])
puts store.map { |item| store.label(item) }.join(', ') unless store.items.empty?
text = <<~TEXT
  A heredoc for #{store.items.size} items.
TEXT
