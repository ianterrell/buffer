pub const ACCOUNT: &str = r"
query Account {
  account {
    id
    name
    email
    timezone
    createdAt
    organizations {
      id
      name
      ownerEmail
      channelCount
    }
  }
}
";

pub const CHANNELS: &str = r"
query Channels($input: ChannelsInput!) {
  channels(input: $input) {
    id
    name
    displayName
    service
    type
    timezone
    isQueuePaused
    isDisconnected
    organizationId
  }
}
";

pub const CHANNEL: &str = r"
query Channel($input: ChannelInput!) {
  channel(input: $input) {
    id
    name
    displayName
    descriptor
    service
    serviceId
    type
    timezone
    isQueuePaused
    isDisconnected
    organizationId
    externalLink
    allowedActions
    postingSchedule {
      day
      times
      paused
    }
  }
}
";

pub const POSTS: &str = r"
query Posts($input: PostsInput!, $first: Int, $after: String) {
  posts(input: $input, first: $first, after: $after) {
    edges {
      cursor
      node { ...PostFields }
    }
    pageInfo {
      startCursor
      endCursor
      hasPreviousPage
      hasNextPage
    }
  }
}

fragment PostFields on Post {
  id
  status
  text
  createdAt
  updatedAt
  dueAt
  sentAt
  schedulingType
  shareMode
  sharedNow
  externalLink
  channelId
  channelService
  allowedActions
  tags { id name color }
  assets { id type mimeType source thumbnail }
  error { message supportUrl }
}
";

pub const POST: &str = r"
query Post($input: PostInput!) {
  post(input: $input) { ...PostFields }
}

fragment PostFields on Post {
  id
  status
  text
  createdAt
  updatedAt
  dueAt
  sentAt
  schedulingType
  shareMode
  sharedNow
  externalLink
  channelId
  channelService
  allowedActions
  tags { id name color }
  assets { id type mimeType source thumbnail }
  error { message supportUrl }
}
";

pub const POST_WITH_METRICS: &str = r"
query Post($input: PostInput!) {
  post(input: $input) {
    ...PostFields
    metrics { type name description value unit }
    metricsUpdatedAt
  }
}

fragment PostFields on Post {
  id
  status
  text
  createdAt
  updatedAt
  dueAt
  sentAt
  schedulingType
  shareMode
  sharedNow
  externalLink
  channelId
  channelService
  allowedActions
  tags { id name color }
  assets { id type mimeType source thumbnail }
  error { message supportUrl }
}
";

pub const CREATE_POST: &str = r"
mutation CreatePost($input: CreatePostInput!) {
  createPost(input: $input) {
    __typename
    ... on PostActionSuccess { post { ...PostFields } }
    ... on MutationError { message }
  }
}

fragment PostFields on Post {
  id status text createdAt updatedAt dueAt sentAt schedulingType shareMode sharedNow
  externalLink channelId channelService allowedActions
  tags { id name color }
  assets { id type mimeType source thumbnail }
  error { message supportUrl }
}
";

pub const EDIT_POST: &str = r"
mutation EditPost($input: EditPostInput!) {
  editPost(input: $input) {
    __typename
    ... on PostActionSuccess { post { ...PostFields } }
    ... on MutationError { message }
  }
}

fragment PostFields on Post {
  id status text createdAt updatedAt dueAt sentAt schedulingType shareMode sharedNow
  externalLink channelId channelService allowedActions
  tags { id name color }
  assets { id type mimeType source thumbnail }
  error { message supportUrl }
}
";

pub const DELETE_POST: &str = r"
mutation DeletePost($input: DeletePostInput!) {
  deletePost(input: $input) {
    __typename
    ... on DeletePostSuccess { id }
    ... on MutationError { message }
  }
}
";

pub const MOVE_POST: &str = r"
mutation MovePost($input: MovePostInQueueInput!) {
  movePostInQueue(input: $input) {
    __typename
    ... on PostActionSuccess { post { ...PostFields } }
    ... on MutationError { message }
  }
}

fragment PostFields on Post {
  id status text createdAt updatedAt dueAt sentAt schedulingType shareMode sharedNow
  externalLink channelId channelService allowedActions
  tags { id name color }
  assets { id type mimeType source thumbnail }
  error { message supportUrl }
}
";
